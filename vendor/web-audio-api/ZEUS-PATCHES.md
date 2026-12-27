# The console's copy of web-audio-api

This folder is the `web-audio-api` crate, version **1.8.0**, as published on
crates.io (https://github.com/orottier/web-audio-api-rs, MIT: see `LICENSE`),
with the changes below. The workspace builds against it through
`[patch.crates-io]` in the root `Cargo.toml`. It is a plain folder, not a
git submodule.

The commit "Vendor web-audio-api 1.8.0, unmodified" holds the crate
untouched; `git diff <that commit> -- vendor/web-audio-api` shows every
change at once.

## Why

- The crate's `HRTF` panning model convolves with a table of measured
  impulse responses (755 KB, plus the `hrtf` crate and its FFTs), loaded
  when an `AudioContext` is made. The console's is arithmetic alone: no
  table, and about a tenth of the work for each source.
- The console decodes sound files itself (`audio/src/decode.rs`: FLAC,
  Vorbis and Opus only), so the crate's decoding, and the codecs that came
  with it, are not built at all.

## The changes

Whole files removed, with the `mod` and `use` lines that named them:

- `resources/IRC_1003_C.bin`: the HRTF table.
- `src/decoding.rs`, and `decode_audio_data` / `decode_audio_data_sync` in
  `src/context/base.rs` with their tests.
- `src/media_element.rs`, `src/node/media_element_source.rs`, and
  `create_media_element_source` in `src/context/online.rs`.
- `src/media_recorder/`.
- `src/io/cpal.rs`, `src/io/cubeb.rs`: the sound devices. The console's
  context has none (`sink_id: "none"`). `src/io/mod.rs` is as upstream has
  it: what it does for those features is compiled out.
- Two tests that read sample files the published crate does not have:
  `test_playing_some_file` (`src/node/audio_buffer_source.rs`) and
  `test_output_against_biquad` (`src/node/iir_filter.rs`).

Added:

- `src/node/panner_hrtf.rs`: the `HRTF` panning model (`HrtfState`).

Changed:

- `src/node/panner.rs`: `HrtfState` and `load_hrtf_processor` are gone;
  the node makes a `panner_hrtf::HrtfState` instead. Two of its tests go by
  the new tail time, and the one that loaded the table is gone. Distance,
  cone and equal-power panning are untouched.
- `src/context/concrete_base.rs`: an `AudioContext` no longer loads the
  HRTF table when it is made.
- `Cargo.toml`: without `symphonia`, `creek`, `hound`, `hrtf`, `cpal` and
  `cubeb`, and the features that were theirs; an empty `[workspace]` so
  its tests run from this folder; lints that keep upstream's now-unused
  code quiet.

Some documentation examples still show `decode_audio_data_sync`: they are
upstream's text, left alone, and no longer compile as doctests.

## Its tests

    cd vendor/web-audio-api
    cargo test --lib

## Asynchronous impulse preparation

`src/node/convolver.rs` splits `set_buffer` into preparation of FFT partitions
and publication to the node. Zeus runs preparation on its audio worker and
publishes only if the same node still wants that impulse.

## Taking a newer upstream version

Replace `src/`, `Cargo.toml`, `LICENSE` and `README.md` with the new
version's in one commit, then make the changes above again in the next.
`src/node/panner_hrtf.rs` is ours alone and carries over as it is; the
places that meet upstream's code are the few lines of `src/node/panner.rs`
around `HrtfState`.
