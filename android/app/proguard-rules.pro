-keep class com.qzyrium.vpn.NativeCore { *; }
-keep class com.qzyrium.vpn.NativeCore$Companion { *; }
-keep class hev.htproxy.TProxyService { *; }

# Keep kotlinx.serialization metadata and serializers for all DTOs (including NativeCore)
-keepattributes *Annotation*, InnerClasses, Signature, RuntimeVisibleAnnotations
-keep class com.qzyrium.vpn.data.** { *; }
-keep @kotlinx.serialization.Serializable class com.qzyrium.vpn.** { *; }
-keepclassmembers class com.qzyrium.vpn.** {
    *** Companion;
}
-keepclasseswithmembers class com.qzyrium.vpn.** {
    kotlinx.serialization.KSerializer serializer(...);
}

-dontwarn okhttp3.**
-dontwarn okio.**
