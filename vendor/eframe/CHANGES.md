# Changes to eframe 0.33.3

This is the published `eframe` 0.33.3 crate with two changes, marked `khort:` in the code:

- `src/native/glow_integration.rs`: if the default OpenGL context cannot be created, versions 3.1 and 3.0 are tried before GLES
- `src/native/epi_integration.rs`: the window stays hidden at start when `KHORT_HIDDEN` is set (start next to the clock)

`eframe` is by Emil Ernerfeldt and the egui contributors, licensed under MIT or Apache-2.0.
