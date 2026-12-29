# Releases · Публикация RefShelf

Current public prerelease: [alpha.3 for Windows and Linux](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.3), manually accepted and published 2026-12-29. Exact tag and artifact hashes are in [STATUS.md](STATUS.md). Prior releases remain unchanged. AppImage and tar.gz are Linux x86_64 portable packages; see [English](en/linux-preview.md) and [русский](ru/linux-preview.md) guides.

The [published Windows x64 alpha.2](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2) is the unsigned archive approved at G6, source `9cd4775`. The downloaded ZIP and checksum were independently verified after publication. See [artifact details](STATUS.md), [English release notes](en/windows-alpha2.md) and [русские примечания](ru/windows-alpha2.md). The [first public alpha.1](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1) is historical and unchanged. The owner selected the Windows release before Linux on 2026-12-23. The checklist below is the process for each candidate; selecting a version does not replace the exact artifact approval at G6.

## Windows x64 alpha candidate · Подготовка

The candidate is a portable ZIP, not an installer and not the HTML prototype. It contains `RefShelf.exe`, the Electron runtime, the standalone CLI at `resources\refshelf.exe`, project license and third-party runtime notices. No standalone FFmpeg or HEIF decoder DLLs are bundled. Do not infer the available features from a provider's or runtime's signature.

Before G6:

- [ ] Build and verify a clean, exact source commit. Run the Windows CLI and desktop smoke checks on the **extracted candidate ZIP**, using an empty disposable library and small synthetic or licensed media. Confirm that the CLI app version, archive name and release notes agree.
- [ ] Record the Windows version/architecture and environment used. A fresh profile on a developer PC or CI runner with prerequisites is not a clean Windows install; if no clean VM was tested, say so plainly. Record separate import, thumbnail, preview, export and codec findings and explicit gaps, not just accepted extensions.
- [ ] Inspect archive contents for licenses/notices and for accidental user files, secrets or absolute workstation paths. Record RefShelf Authenticode status; do not describe an unsigned package as signed.
- [ ] Record the filename, detached archive SHA-256, source commit, internal manifest, version, requirements and limitations in the candidate notes. Archive and review them without publishing or tagging.
- [ ] **STOP: G6.** The owner approves this exact archive and SHA-256 explicitly. Do not substitute a different build without a new approval.
- [ ] Only after approval, publish the verified candidate, check the downloaded asset's SHA-256 and update status/download links.

Release publication, if wired into GitHub Actions, uses a protected `release` environment and a manual gate. Running a build or uploading a workflow artifact is not permission to tag or publish. Record the owner's approval separately from commits or CI results.

## HTML prototype · Отдельный пакет прототипа

```powershell
npm run bundle:prototype
```

This produces `dist/refshelf-prototype/` with standalone HTML, README, LICENSE, third-party notices and SHA256SUMS. **Prototype bundle (not desktop)** is separate from the Windows candidate. It is not a Windows app or installer.
