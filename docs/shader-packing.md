# 16-bit shader outputs

Set `YOTIKZ_HALF_PAIRS=1` to pack eligible outputs or `YOTIKZ_HALF_PAIRS=0` to disable packing. The default stays off unless `YOTIKZ_NATIVE30=1` is set on NVIDIA outside Wine. Switching modes can rebuild shader caches.

Adapted from [Mandy 17ed6d0](https://clearfieldswimming.com/leonida/mandy/src/commit/17ed6d0ff4796542c85e5a6b39daa48be0b0547a/crates/leonida-shader/src/emit/hpairs.rs) under GPL-3.0-or-later.
