# Linux compatible packaging

Goal: make alpha.3 accessible on mainstream x86_64 glibc desktops without rewriting the product. Ubuntu 22.04 is the build floor (glibc 2.35). Keep the validated tar.gz and add an optional AppImage of the same application bytes. Windows and release tags stay unchanged until acceptance.

Approach: reuse the existing Rust/Electron portable packager on Jammy; compare required GLIBC symbols and run the already verified CLI smoke. Wrap only its manifest-verified payload in an AppDir with an AppRun, desktop entry and icon; pin appimagetool and type2-runtime downloads by SHA-256. Extract the result without FUSE in a disposable build directory and verify unchanged payload/hash, ELF floor and CLI version. Test the extracted desktop separately with the sandbox enabled, and document that native FUSE/desktop integration needs manual testing. No Flatpak, installer, ARM, auto-update or public release here. Do not mount personal files into the builder.

Execution: (1) Build existing exact product commit on Ubuntu 22.04, verify tar and GLIBC; (2) add wrapper script and its fail-closed tests; (3) build and extract AppImage, compare every original payload file and run synthetic library smoke; (4) document user entry points and limitations, retain sources/test evidence in draft branch; (5) deliver both exact archives privately and request manual Linux acceptance.

## Candidate evidence

Private Ubuntu 22.04.5 container, glibc 2.35; source 8990ae59016500fdb519e3f87317a92b59a53051; CLI needs GLIBC_2.34, Electron executable GLIBC_2.25. Portable archive and AppImage extraction, exact payload hashes, permission guard, CLI version and synthetic import/check passed. Portable SHA-256 fdcd2d216baf703db1363670ff5229a05505e9576f2989fb8b8d851436131cbb. AppImage SHA-256 17d38821c912975a4c10120d3608627caf6f9b289cf79de173384cc994ffa27a. FUSE mounting was not available in the private container, so native desktop AppImage acceptance remains open. The pinned runtime license and corresponding upstream source reference are included; complete third-party distribution license review remains a release gate. No release published.
