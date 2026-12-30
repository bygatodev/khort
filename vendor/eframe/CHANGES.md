# Changes to eframe 0.33.3

This is the published `eframe` 0.33.3 crate with several changes, marked `khort:` in the code:

- `src/native/glow_integration.rs`: if the default OpenGL context cannot be created, versions 3.1 and 3.0 are tried before GLES
- `src/native/epi_integration.rs`: the window stays hidden at start when `KHORT_HIDDEN` is set (start next to the clock)
- `src/native/run.rs`: the loop waits for the requested redraw instead of polling, so a window hidden next to the clock uses no processor time
- `src/native/glow_integration.rs`: raw mouse motion no longer repaints the window, only motion over the window does
- `src/native/run.rs`: at most about 66 frames per second. The programs switch vsync off: NVIDIA drivers wait for it in a busy loop

`eframe` is by Emil Ernerfeldt and the egui contributors, licensed under MIT or Apache-2.0.
