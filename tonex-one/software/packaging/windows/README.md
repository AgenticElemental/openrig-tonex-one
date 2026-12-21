# Windows CI, Build Provenance & SignPath Foundation Signing

This directory holds the GitHub Actions Windows release workflow (`github-workflow-windows.yml`), copied to `.github/workflows/windows.yml` in the public mirror `askitcommv-bit/openrig-tonex-one` on publish.

## How the Workflow Works Out of the Box

On every `v*` tag push (or manual `workflow_dispatch`):

1. Checks out the repository and updates the stable Rust toolchain with Cargo caching.
2. Reads the version from `tonex-one/software/Cargo.toml`, fails fast if a pushed `v*` tag does not match, and exports `EXE_NAME`.
3. Runs unit/integration tests for both the shared `core/` crates and the `tonex-one/software` workspace (`--locked`).
4. Builds and packages `OpenRig-for-ToneX-One-v<version>.exe` and `.sha256` via `scripts/package.ps1` (which writes to repo-root `dist/` in the single-repo public mirror, handles path-remapping hygiene, targets `--bin openrig-tonex-one`, and embeds optional `TONE3000_PUBLISHABLE_KEY`).
5. Uploads the unsigned `.exe` as a workflow artifact (`OpenRig-for-ToneX-One-Windows-unsigned`).
6. On pushed `v*` tags only (never on manual branch dispatches), if SignPath Foundation signing is configured (below), submits the artifact to SignPath, verifies the Authenticode signature, replaces `dist/<EXE_NAME>`, and regenerates `dist/<EXE_NAME>.sha256`.
7. Uploads the final `.exe` and `.sha256` as `OpenRig-for-ToneX-One-Windows`.
8. Generates a cryptographic SLSA Build Provenance attestation on the final `.exe` using `actions/attest-build-provenance@v4`.
9. On pushed `v*` tags, attaches the final `.exe` and `.sha256` to the GitHub Release if it exists, refusing to overwrite already-attached versioned assets and failing loudly on non-404 API/auth errors. (Re-running a failed tag build via GitHub's "Re-run jobs" button preserves `event_name == 'push'`.)

## SignPath Foundation Enrollment Checklist

OpenRig uses free open-source Windows code signing through the **SignPath Foundation** (`https://signpath.org/`). Until enrollment is complete and the repository secret/variables below are set, the signing step is skipped automatically and builds still ship with SHA-256 checksums and GitHub Build Provenance attestations.

1. Apply for a SignPath Foundation open-source account pointing to:
   - Repository: `https://github.com/askitcommv-bit/openrig-tonex-one`
   - Policy: `CODE_SIGNING_POLICY.md` at the repository root
2. Install the SignPath GitHub App on `askitcommv-bit/openrig-tonex-one` and configure GitHub Actions as the trusted build system (see [SignPath GitHub Actions docs](https://docs.signpath.io/trusted-build-systems/github)).
3. Create the SignPath Artifact Configuration for `OpenRig-for-ToneX-One-v*.exe` and the `release-signing` policy.
   - **Important:** `actions/upload-artifact@v4` wraps the uploaded `.exe` inside a ZIP archive. The SignPath Artifact Configuration must define a `<zip-file>` root containing the Authenticode `<pe-file>` signing rule for `OpenRig-for-ToneX-One-v*.exe`.
4. In GitHub repository settings (**Settings -> Secrets and variables -> Actions**), add:
   - Secret: `SIGNPATH_API_TOKEN`
   - Variable: `SIGNPATH_ORGANIZATION_ID`
   - Variable: `SIGNPATH_PROJECT_SLUG`
   - Variable (optional): `SIGNPATH_SIGNING_POLICY` (defaults to `release-signing`)
   - Variable (optional): `SIGNPATH_ARTIFACT_CONFIG`
5. Push a `v*` tag. Signing and release attachment run strictly on pushed `v*` tags (never manual `workflow_dispatch` runs, even when dispatched against an existing tag; re-running a failed tag build via GitHub's "Re-run jobs" preserves `event_name == 'push'`). On SignPath-configured repos, the workflow verifies Authenticode (`Status == Valid`), regenerates `.sha256`, attests build provenance on the signed `.exe`, and uploads both files to the release.

## Verifying a Released Binary

Verify GitHub SLSA Build Provenance:

```powershell
gh attestation verify OpenRig-for-ToneX-One-v<version>.exe --repo askitcommv-bit/openrig-tonex-one
```

Verify the Authenticode signature (once SignPath signing is active):

```powershell
Get-AuthenticodeSignature OpenRig-for-ToneX-One-v<version>.exe
```
