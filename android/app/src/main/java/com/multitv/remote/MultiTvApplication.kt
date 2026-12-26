package com.multitv.remote

import android.app.Application
import coil.ImageLoader
import coil.ImageLoaderFactory
import com.multitv.remote.protocols.createCoilRoutingOkHttpClient

class MultiTvApplication : Application(), ImageLoaderFactory {

    override fun newImageLoader(): ImageLoader {
        return ImageLoader.Builder(applicationContext)
            .callFactory(
                createCoilRoutingOkHttpClient(
                    connectTimeoutMs = 3_000L,
                    readTimeoutMs = 5_000L,
                    writeTimeoutMs = 3_000L
                )
            )
            .crossfade(true)
            .build()
    }
}
