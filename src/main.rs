mod app_state;
mod features;
mod shared;

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use crate::app_state::{AppConfig, AppState};
use crate::shared::infra::ecp_reqwest::ReqwestEcpGateway;
use crate::shared::infra::file_storage::FileStorage;
use crate::shared::infra::firetv_lightning::FireTvLightningGateway;
use crate::shared::infra::lan_network::SystemLanDiscovery;
use crate::shared::infra::rca_recorder::RcaRecorder;
use crate::shared::infra::webos_ssap::LgWebOsSsapAdapter;
use crate::shared::infra::wol_socket::UdpWolSender;
use crate::shared::ports::{
    DiagnosticsPort, EcpGateway, FireTvGateway, LanDiscoveryPort, StoragePort, WebOsGateway,
    WolPort,
};

#[tokio::main]
async fn main() -> ExitCode {
    let _ = dotenvy::dotenv();
    let config = AppConfig::from_env();

    if std::env::args().any(|arg| arg == "--healthcheck") {
        return run_healthcheck(config.port).await;
    }

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("roku_web=info,tower_http=info"));
    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .compact()
        .init();

    let ecp: Arc<dyn EcpGateway> = match ReqwestEcpGateway::new() {
        Ok(gw) => Arc::new(gw),
        Err(err) => {
            tracing::error!("No se pudo inicializar ReqwestEcpGateway: {:?}", err);
            return ExitCode::FAILURE;
        }
    };
    let firetv: Arc<dyn FireTvGateway> = match FireTvLightningGateway::new() {
        Ok(gw) => Arc::new(gw),
        Err(err) => {
            tracing::error!("No se pudo inicializar FireTvLightningGateway: {:?}", err);
            return ExitCode::FAILURE;
        }
    };
    let webos: Arc<dyn WebOsGateway> = match LgWebOsSsapAdapter::new() {
        Ok(gw) => Arc::new(gw),
        Err(err) => {
            tracing::error!("No se pudo inicializar LgWebOsSsapAdapter: {:?}", err);
            return ExitCode::FAILURE;
        }
    };
    let lan: Arc<dyn LanDiscoveryPort> = Arc::new(SystemLanDiscovery::new());
    let wol: Arc<dyn WolPort> = Arc::new(UdpWolSender::new());
    let storage: Arc<dyn StoragePort> = Arc::new(FileStorage::new(config.data_dir.clone()));
    let diagnostics: Arc<dyn DiagnosticsPort> = Arc::new(RcaRecorder::new());

    let state = AppState::with_gateways(
        config.clone(),
        ecp,
        firetv,
        webos,
        lan.clone(),
        wol,
        storage.clone(),
        diagnostics,
    );

    // Hydrate Multi-TV registry from ./data/devices.json (with automatic v1 device.json -> v2 migration)
    match storage.load_devices_file().await {
        Ok(Some(file)) => {
            let count = file.devices.len();
            let active = file.active_device_id.clone();
            state.registry.write().await.hydrate_from_file(file);
            tracing::info!(
                devices = count,
                active_device_id = ?active,
                "Registro Multi-TV hidratado desde almacenamiento local"
            );
        }
        Ok(None) => {
            tracing::info!("Sin dispositivos persistidos aún (esperando Setup inicial o env)");
        }
        Err(err) => {
            tracing::warn!("Error cargando data/devices.json: {:?}", err);
        }
    }

    let app = features::build_router(state.clone());

    let bind_addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let listener = match TcpListener::bind(bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("No se pudo abrir el puerto {}: {}", config.port, e);
            return ExitCode::FAILURE;
        }
    };

    let lan_ip = lan.detect_local_lan_ip().await;
    tracing::info!("==================================================");
    tracing::info!("  Multi-TV Web Hub (roku-web: Roku + Fire TV + LG webOS)");
    tracing::info!("  Local : http://127.0.0.1:{}", config.port);
    if let Some(ip) = lan_ip {
        tracing::info!("  LAN   : http://{}:{}", ip, config.port);
    }
    tracing::info!("  WWW   : {}", config.www_dir.display());
    tracing::info!("  DATA  : {}", config.data_dir.display());
    tracing::info!("==================================================");

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        tracing::error!("Error fatal en servidor HTTP: {}", e);
        return ExitCode::FAILURE;
    }

    tracing::info!("Servidor roku-web detenido limpiamente.");
    ExitCode::SUCCESS
}

async fn run_healthcheck(port: u16) -> ExitCode {
    let url = format!("http://127.0.0.1:{port}/api/health");
    let client = match reqwest::Client::builder()
        .http1_only()
        .timeout(Duration::from_secs(2))
        .build()
    {
        Ok(c) => c,
        Err(_) => return ExitCode::FAILURE,
    };

    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut sigterm) = signal(SignalKind::terminate()) {
            sigterm.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
