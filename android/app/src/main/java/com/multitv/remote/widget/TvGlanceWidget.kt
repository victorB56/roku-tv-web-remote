package com.multitv.remote.widget

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.action.ActionParameters
import androidx.glance.action.actionParametersOf
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import com.multitv.remote.data.DeviceStore
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.protocols.TvDriverRegistry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private val PARAM_ACTION = ActionParameters.Key<String>("widget_action")

class TvGlanceWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = TvGlanceWidget()
}

class TvGlanceWidget : GlanceAppWidget() {

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val store = DeviceStore(context)
        val prefs = store.getPreferences()
        val device = prefs.activeDevice

        provideContent {
            TvWidgetContent(device = device)
        }
    }

    @Composable
    private fun TvWidgetContent(device: TvDevice?) {
        val brand = device?.brand ?: TvBrand.ANDROID_TV
        val accent = when (brand) {
            TvBrand.ANDROID_TV -> Color(0xFF10B981)
            TvBrand.LG_WEBOS -> Color(0xFFE0005A)
            TvBrand.ROKU -> Color(0xFF8B5CF6)
            TvBrand.FIRE_TV -> Color(0xFFF97316)
        }
        val surfaceBg = when (brand) {
            TvBrand.ANDROID_TV -> Color(0xFF0E1C18)
            TvBrand.LG_WEBOS -> Color(0xFF181016)
            TvBrand.ROKU -> Color(0xFF151221)
            TvBrand.FIRE_TV -> Color(0xFF1C130D)
        }
        val title = if (device != null) {
            "${device.room} · ${device.brand.displayName} ▾"
        } else {
            "Sin TV · Abrir app"
        }

        val thirdLabel = when {
            brand == TvBrand.ANDROID_TV -> "Guía"
            brand.supportsInputs -> "HDMI 1"
            else -> "Inicio"
        }
        val thirdAction = when {
            brand == TvBrand.ANDROID_TV -> "guide"
            brand.supportsInputs -> "hdmi1"
            else -> "home"
        }

        Column(
            modifier = GlanceModifier
                .fillMaxSize()
                .background(ColorProvider(surfaceBg))
                .cornerRadius(24.dp)
                .padding(12.dp),
            verticalAlignment = Alignment.Vertical.CenterVertically
        ) {
            // Top Row: Active TV Selector Pill (cycles TV) + Power On/Off
            Row(
                modifier = GlanceModifier.fillMaxWidth(),
                verticalAlignment = Alignment.Vertical.CenterVertically
            ) {
                Box(
                    modifier = GlanceModifier
                        .defaultWeight()
                        .background(ColorProvider(Color(0xB3000000)))
                        .cornerRadius(16.dp)
                        .clickable(actionRunCallback<CycleTvAction>())
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    contentAlignment = Alignment.CenterStart
                ) {
                    Text(
                        text = title,
                        style = TextStyle(
                            color = ColorProvider(Color.White),
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold
                        ),
                        maxLines = 1
                    )
                }

                Spacer(GlanceModifier.width(8.dp))

                Box(
                    modifier = GlanceModifier
                        .background(ColorProvider(Color(0xFF059669)))
                        .cornerRadius(16.dp)
                        .clickable(
                            actionRunCallback<WidgetCommandAction>(
                                actionParametersOf(PARAM_ACTION to "power")
                            )
                        )
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = "⏻ On/Off",
                        style = TextStyle(
                            color = ColorProvider(Color.White),
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold
                        )
                    )
                }
            }

            Spacer(GlanceModifier.height(8.dp))

            // Middle Row: Vol -, Mute, Vol +
            Row(
                modifier = GlanceModifier.fillMaxWidth(),
                verticalAlignment = Alignment.Vertical.CenterVertically
            ) {
                WidgetPillButton(
                    label = "Vol −",
                    bg = Color(0xCC111218),
                    action = "vol_down",
                    modifier = GlanceModifier.defaultWeight()
                )
                Spacer(GlanceModifier.width(6.dp))
                WidgetPillButton(
                    label = "Silencio",
                    bg = Color(0xCC111218),
                    action = "mute",
                    modifier = GlanceModifier.defaultWeight()
                )
                Spacer(GlanceModifier.width(6.dp))
                WidgetPillButton(
                    label = "Vol +",
                    bg = Color(0xCC111218),
                    action = "vol_up",
                    modifier = GlanceModifier.defaultWeight()
                )
            }

            Spacer(GlanceModifier.height(8.dp))

            // Bottom Row: Netflix, YouTube, Adaptive 3rd Shortcut
            Row(
                modifier = GlanceModifier.fillMaxWidth(),
                verticalAlignment = Alignment.Vertical.CenterVertically
            ) {
                WidgetPillButton(
                    label = "Netflix",
                    bg = Color(0xFFE50914),
                    action = "netflix",
                    modifier = GlanceModifier.defaultWeight()
                )
                Spacer(GlanceModifier.width(6.dp))
                WidgetPillButton(
                    label = "YouTube",
                    bg = Color(0xFFFF0000),
                    action = "youtube",
                    modifier = GlanceModifier.defaultWeight()
                )
                Spacer(GlanceModifier.width(6.dp))
                WidgetPillButton(
                    label = thirdLabel,
                    bg = accent,
                    action = thirdAction,
                    modifier = GlanceModifier.defaultWeight()
                )
            }
        }
    }

    @Composable
    private fun WidgetPillButton(
        label: String,
        bg: Color,
        action: String,
        modifier: GlanceModifier = GlanceModifier
    ) {
        Box(
            modifier = modifier
                .background(ColorProvider(bg))
                .cornerRadius(14.dp)
                .clickable(
                    actionRunCallback<WidgetCommandAction>(
                        actionParametersOf(PARAM_ACTION to action)
                    )
                )
                .padding(vertical = 9.dp, horizontal = 6.dp),
            contentAlignment = Alignment.Center
        ) {
            Text(
                text = label,
                style = TextStyle(
                    color = ColorProvider(Color.White),
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold
                ),
                maxLines = 1
            )
        }
    }
}

class CycleTvAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters
    ) {
        val store = DeviceStore(context)
        store.cycleActiveDevice()
        TvGlanceWidget().update(context, glanceId)
    }
}

class WidgetCommandAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters
    ) {
        val action = parameters[PARAM_ACTION] ?: return
        val store = DeviceStore(context)
        val device = store.getPreferences().activeDevice ?: return
        val registry = TvDriverRegistry(context.applicationContext)

        withContext(Dispatchers.IO) {
            try {
                when (action) {
                    "power" -> {
                        val state = registry.getLiveState(device).getOrNull()
                        if (state?.poweredOn == true) {
                            registry.sendKey(device, RemoteKey.POWER_OFF)
                        } else {
                            registry.wake(device)
                            registry.sendKey(device, RemoteKey.POWER_ON)
                        }
                    }
                    "vol_down" -> registry.sendKey(device, RemoteKey.VOL_DOWN)
                    "vol_up" -> registry.sendKey(device, RemoteKey.VOL_UP)
                    "mute" -> registry.sendKey(device, RemoteKey.MUTE)
                    "guide" -> registry.sendKey(device, RemoteKey.GUIDE)
                    "home" -> registry.sendKey(device, RemoteKey.HOME)
                    "hdmi1" -> {
                        val inputId = if (device.brand == TvBrand.ROKU) "tvinput.hdmi1" else "HDMI_1"
                        registry.switchInput(device, inputId)
                        store.updateActiveInput(device.id, "HDMI 1")
                    }
                    "netflix" -> {
                        val appId = when (device.brand) {
                            TvBrand.ANDROID_TV -> "https://www.netflix.com/title"
                            TvBrand.ROKU -> "12"
                            TvBrand.LG_WEBOS -> "netflix"
                            TvBrand.FIRE_TV -> "com.netflix.ninja"
                        }
                        registry.launchApp(device, appId)
                    }
                    "youtube" -> {
                        val appId = when (device.brand) {
                            TvBrand.ANDROID_TV -> "https://www.youtube.com"
                            TvBrand.ROKU -> "837"
                            TvBrand.LG_WEBOS -> "youtube.leanback.v4"
                            TvBrand.FIRE_TV -> "com.amazon.firetv.youtube"
                        }
                        registry.launchApp(device, appId)
                    }
                }
            } finally {
                registry.close()
            }
        }
        TvGlanceWidget().update(context, glanceId)
    }
}
