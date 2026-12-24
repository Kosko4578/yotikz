# Memory management

Set `YOTIKZ_NATIVE30=1` for smaller heaps on low budgets and earlier eviction of unused resources under memory pressure. Texture detail can drop and revisiting an area may require more streaming. The read pool can retain up to 128 MiB of idle system memory. On PCs with more RAM the staging buffer can also grow.

Adapted from DarlingLucia 7f58f97, Vodka b97d1a9, Hyperport cbec8e2, Mandy 17ed6d0, VIvidia cc11220, dingus-schmingus 06d8926 and Tequesta 9d2d6b7. See the project [license](../LICENSE) and [donor notices](../integration-notices).
