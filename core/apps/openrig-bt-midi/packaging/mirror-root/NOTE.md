# Files for the public repo root

The public repo `askitcommv-bit/openrig-bt-midi` is published as snapshots with `core/` inside
(the app is `core/apps/openrig-bt-midi`). Files in this folder belong at **the root of that
repo**, so copy them there on every publish:

| Here | In the public repo |
|---|---|
| `README.md` | `README.md` |
| `github-workflow-android.yml` | `.github/workflows/android.yml` |

Edit them **here**, never only in a clone of the public repo, or the next publish loses them.

## Publishing a release (by hand, from the user's machine)

1. Bump `version` in `core/apps/openrig-bt-midi/Cargo.toml` (a released version is never rebuilt).
2. Build with the release key: `core/packaging/android/build-apk.ps1 -App core/apps/openrig-bt-midi -Release`
   (the key from `core/packaging/android/keystore.properties` or the `OPENRIG_ANDROID_*` variables).
3. Copy a snapshot of `core/` and these root files into the mirror clone, commit, tag `vX.Y.Z`.
4. Create the GitHub release for the tag and attach `OpenRig-BT-Midi-vX.Y.Z-android.N.apk` and
   its `.sha256` from `dist/openrig-bt-midi/`. The in-app updater looks for exactly these names
   (highest N of the tag's version) and refuses an APK without its `.sha256`. Build releases in
   one place (this PC or the workflow): N counts per `dist/` folder, and a lower N than the
   installed build isn't offered as an update.

Or let the workflow build it: with the release key in the repository secrets (see the workflow's
header), pushing the tag builds, signs and attaches the APK. Use one way per release, not both:
the two builds would have different build numbers.
