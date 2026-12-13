# Pipeline lists

What the runs Yotikz was made from drew with, read by the layer at every start beside its cache's
own lists (`bin\pipeline-lists` in the package). With them a first start already makes, while the
game's menu shows, the pipelines those runs drew with, and keeps them, so their first draws in play
do not wait for them.

- `drawn-pipelines.txt`: one key a line, a run naming each key once; a line can carry a count of
  runs after the key.
- `quad-pipelines.txt`: one key a line, the pipelines a draw asked a quad mask variant of.

A key is a hash of a pipeline's shaders' hashes and its state, as the layer works it out. Nothing
of the game is in them. To grow them, append the same files from a run's `cache\pipelines`.
- `static-sampler-order.txt`: the static samplers the game's shaders use (filter, addressing, bias,
  anisotropy, compare, border, level range: ten hex words a line), in the order NVIDIA's driver is
  given them at every start. A first start with no list in its cache takes this one, so its
  pipelines are made once with the samplers in their places (no blocky shadows on later starts).
