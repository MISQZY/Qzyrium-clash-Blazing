# Keep R8 shrinking/optimization while preserving readable open-source symbol names
# to reduce Play Protect false positives and simplify crash/review analysis.
-dontobfuscate

-keep class com.qzyrium.vpn.NativeCore { *; }
-keep class com.qzyrium.vpn.NativeCore$Companion { *; }
-keep class hev.htproxy.TProxyService { *; }

# Keep kotlinx.serialization metadata and serializers for all DTOs (including NativeCore)
-keepattributes *Annotation*, InnerClasses, Signature, RuntimeVisibleAnnotations
-keep enum com.qzyrium.vpn.data.** { *; }
-keep @kotlinx.serialization.Serializable class com.qzyrium.vpn.** { *; }
-keepclassmembers @kotlinx.serialization.Serializable class com.qzyrium.vpn.** {
    *** Companion;
}
-keepclasseswithmembers class com.qzyrium.vpn.** {
    kotlinx.serialization.KSerializer serializer(...);
}

-dontwarn okhttp3.**
-dontwarn okio.**
