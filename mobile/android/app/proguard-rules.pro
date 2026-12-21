# WebRTC's native code finds its Java classes and methods by name over JNI, and the AAR ships no keep rules.
# JNI Zero is the JNI glue bundled in the same AAR.
-keep class org.webrtc.** { *; }
-keep class org.jni_zero.** { *; }
# Generated class the AAR does not ship. Only JniZero.setJniClassLoader refers to it, and debug builds run without it too.
-dontwarn org.jni_zero.JniZeroJni
