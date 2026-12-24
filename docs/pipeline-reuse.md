# Pipeline reuse

Startup waits for the background reader to finish listing pipelines before treating the queue as empty. This can extend loading. Cache misses and driver changes can still cause compilation.

For the layer executable, `YOTIKZ_NATIVE30=1` enables packed storage and root signature reuse. With `YOTIKZ_SHADER_WAIT=needed` and local draw history, startup prepares a selection of recorded pipelines. `YOTIKZ_LAZY_PIPELINES=0` disables selection. `YOTIKZ_WARM_SIBLINGS=0` skips related states. `YOTIKZ_PIPELINE_QUEUE_IN_PLAY=0` disables queueing new graphics pipelines during play. Use one process per cache.

Adapted from ReVIve 629f4dd, Vodka b97d1a9, Hyperport cbec8e2, Mandy 17ed6d0, Kelvaroq 233b89f, VIvidia cc11220, Butuca's Build f053dc1, Tequesta 9d2d6b7 and dingus-schmingus 06d8926. See the project [license](../LICENSE) and [donor notices](../integration-notices).
