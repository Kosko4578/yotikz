# Native 1080p

Put an empty `native30.enabled` file next to the launcher to request 1920 x 1080 at 30 FPS with frame generation off. Remove it to restore your saved settings. The profile uses FSR at 1:1 for antialiasing and sets `YOTIKZ_NATIVE30=1`. Check the FSR dispatch in the log to confirm both sizes. Rendering at full resolution can cost more video memory.

The profile sizes indirect dispatches for the output and adjusts ray tracing work. `YOTIKZ_SMART_SPLIT=0` disables adaptive dispatch sizing and `YOTIKZ_OPT_RT_COUNTERS_CARD=0` disables GPU counter placement.

Adapted from Vodka b97d1a9, ReVIve 629f4dd and Mandy 17ed6d0. See the project [license](../LICENSE) and [donor notices](../integration-notices).
