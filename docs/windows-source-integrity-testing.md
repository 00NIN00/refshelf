# Windows extracted-CLI source integrity regression

The Windows packaging smoke now runs `tools/test-windows-source-integrity.cjs` against the CLI extracted from its independently checksum-verified ZIP. This is a deterministic application-level regression, not a hardware/media-recovery test or a full GUI acceptance test.

The fixture creates a fresh scratch directory, generates its own PNGs, copies the repository's existing GIF and MP4 fixtures, and adds duplicate names, malformed files, Unicode names, unimported non-media files and an excluded sibling directory. It captures the complete source tree inventory before import and compares the relative paths, file count, SHA-256, byte length, creation/write times and file identity after every operation. Access times are intentionally not compared because hashing itself reads the originals. Imported copies must match their sources at import and after subsequent operations. No original is explicitly renamed, deleted, moved to Recycle Bin or sent to the clipboard.

The default test verifies copy-import, rejected malformed media, duplicate import, connected-folder indexing/rescan/disconnect, metadata changes, preview path resolution, decoded image thumbnails, video preview path readability and verified export leases. It ends with a catalog integrity check and retains pre/post inventory JSON beside the disposable fixture. The test only uses the new synthetic library and sources under that created folder; it does not operate on a real library.

Run against an existing extracted and trusted Windows CLI without building or publishing another archive:

```powershell
node tools/test-windows-source-integrity.cjs '<absolute-extracted-folder>/resources/refshelf.exe' '<existing-disposable-scratch-parent>'
```

The opt-in larger variant generates 64 copy-import and 96 connected PNGs, runs a separate preview reader during a rescan, and repeats all preservation checks. It is not part of ordinary CI:

```powershell
node tools/test-windows-source-integrity.cjs '<absolute-extracted-folder>/resources/refshelf.exe' '<existing-disposable-scratch-parent>' --stress
```

Use a new owner-controlled local directory with adequate free space. Retain the output on failure for review; after verification, discard only the identified synthetic `source-integrity-*` fixture when no test process is using it. Never substitute personal or removable-drive files for these fixtures.

For a deeper opt-in probe, a developer can generate enough synthetic media to keep a copy-import active, launch the trusted extracted CLI in a **new process group** under Python on Windows (`subprocess.CREATE_NEW_PROCESS_GROUP`), then send a targeted `signal.CTRL_BREAK_EVENT` to that child only. Verify that pending files report `cancelled`, committed copies match their SHA-256, `refshelf library check` succeeds and the complete original inventory remains unchanged. If a console signal cannot be delivered or the operation finishes before cancellation, report that as untested; do not broadcast Ctrl+C to processes or terminate unrelated applications. The ordinary Rust suite separately tests deterministic import and source-scan cancellation (`cancelled_batch_does_not_create_owned_files`, `cancelled_update_never_confirms_missing`), so timed cancellation is intentionally not an unstable packaging CI requirement.

A separate opt-in ACL probe can apply an inherited write/delete deny ACE **only to a newly created synthetic fixture folder**, verify actual denied write-open and DELETE access without modifying the file, then index, preview and copy from that read-only source. Remove only the test ACE afterward. Never change ACLs on an existing library, original personal files or system directories. ACL and signal probes are intentionally not required by hosted CI.

A pass validates these ordinary read-only-source operations on a healthy local filesystem. It does not prove that every storage device or driver is healthy, eliminate all power-loss/race risks, or certify every GUI or explicit destructive command.