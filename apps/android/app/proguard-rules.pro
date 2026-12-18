# The Rust core is reached through UniFFI's generated Kotlin, which calls into the native library
# through JNA. JNA finds structures, callbacks and the library interface by reflection, so none of
# them may be renamed or removed.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class app.yozma.core.** { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**
