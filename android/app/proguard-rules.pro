# MultiTV Remote R8 / ProGuard rules

-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod,SourceFile,LineNumberTable

# --- kotlinx.serialization ---
-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class com.multitv.remote.**$$serializer { *; }
-keepclassmembers class com.multitv.remote.** {
    *** Companion;
}
-keepclasseswithmembers class com.multitv.remote.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep @kotlinx.serialization.Serializable class ** { *; }
-keepclassmembers class * {
    @kotlinx.serialization.SerialName <fields>;
}

# Keep all serialized models and enums intact
-keep class com.multitv.remote.data.model.** { *; }
-keepclassmembers enum com.multitv.remote.data.model.** {
    public static **[] values();
    public static ** valueOf(java.lang.String);
}

# --- Application & Coil ---
-keep class com.multitv.remote.MultiTvApplication { *; }
-keep class * implements coil.ImageLoaderFactory { *; }
-keep class coil.** { *; }
-dontwarn coil.**

# --- OkHttp / Okio ---
-dontwarn okhttp3.**
-dontwarn okio.**
-dontwarn javax.annotation.**
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
-keepnames class okhttp3.internal.publicsuffix.PublicSuffixDatabase

# --- AndroidX DataStore ---
-keep class androidx.datastore.** { *; }
-keepclassmembers class * extends androidx.datastore.preferences.protobuf.GeneratedMessageLite {
    <fields>;
}
-dontwarn androidx.datastore.**

# --- Jetpack Glance Widgets & Quick Settings Tile ---
-keep class com.multitv.remote.widget.TvGlanceWidget { *; }
-keep class com.multitv.remote.widget.TvGlanceWidgetReceiver { *; }
-keep class com.multitv.remote.widget.CycleTvAction { *; }
-keep class com.multitv.remote.widget.WidgetCommandAction { *; }
-keep class com.multitv.remote.widget.TvQuickTileService { *; }
-keep class * extends androidx.glance.appwidget.GlanceAppWidget {
    public <init>(...);
}
-keep class * extends androidx.glance.appwidget.GlanceAppWidgetReceiver {
    public <init>(...);
}
-keep class * implements androidx.glance.appwidget.action.ActionCallback {
    public <init>(...);
}
-dontwarn androidx.glance.**
