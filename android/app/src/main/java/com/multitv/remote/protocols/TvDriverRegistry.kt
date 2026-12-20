package com.multitv.remote.protocols

import android.content.Context
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.protocols.androidtv.AndroidTvRemote2Driver
import com.multitv.remote.protocols.firetv.FireTvLightningDriver
import com.multitv.remote.protocols.roku.RokuEcpDriver
import com.multitv.remote.protocols.webos.WebOsSsapDriver

class TvDriverRegistry(context: Context) : TvDriverDispatcher {

    private val appContext = context.applicationContext

    val wolSender: WolSender = WolSender(appContext)
    val discoveryManager: DiscoveryManager = DiscoveryManager(appContext)

    private val rokuDriver = RokuEcpDriver(wolSender)
    private val webOsDriver = WebOsSsapDriver(wolSender)
    private val fireTvDriver = FireTvLightningDriver(wolSender)
    private val androidTvDriver = AndroidTvRemote2Driver(appContext, wolSender)

    private val allDrivers: List<TvDriver> = listOf(
        rokuDriver,
        webOsDriver,
        fireTvDriver,
        androidTvDriver
    )

    override fun driverFor(brand: TvBrand): TvDriver = when (brand) {
        TvBrand.ROKU -> rokuDriver
        TvBrand.LG_WEBOS -> webOsDriver
        TvBrand.FIRE_TV -> fireTvDriver
        TvBrand.ANDROID_TV -> androidTvDriver
    }

    override fun disconnect(deviceId: String) {
        allDrivers.forEach { it.disconnect(deviceId) }
    }

    override fun close() {
        allDrivers.forEach { it.close() }
    }
}
