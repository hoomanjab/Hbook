# Keep JNI bridge class and its methods
-keep class com.hooman.hbook.HbookJni {
    *;
}

# Keep EpubChapter data class
-keep class com.hooman.hbook.EpubChapter {
    *;
}

# Keep HbookJni$Mark inner class
-keep class com.hooman.hbook.HbookJni$Mark {
    *;
}

# Keep Gson for JSON serialization
-keep class com.google.gson.** { *; }
-keepattributes Signature
-keepattributes *Annotation*

# Keep JNI native methods
-keepclasseswithmembernames class * {
    native <methods>;
}