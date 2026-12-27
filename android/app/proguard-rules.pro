# What the release build (R8) must keep.

# The engine is reached through JNA, which finds Java classes, fields and methods by name at run
# time: the generated bindings (uniffi.*) and JNA itself are kept whole.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.** { *; }
# Glance widget actions instantiate ActionCallback subclasses by reflection.
-keep class * implements androidx.glance.appwidget.action.ActionCallback { <init>(); }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**
# Navigation 3 saves each tab's back stack by its keys' classes and serializers, found by
# reflection when the stack is restored (ui/shell/Keys.kt).
-keep class io.github.yashwanthkamireddi.skykeep.ui.shell.Key { *; }
-keep class * implements io.github.yashwanthkamireddi.skykeep.ui.shell.Key { *; }
-keep class io.github.yashwanthkamireddi.skykeep.ui.shell.Key$*$$serializer { *; }
