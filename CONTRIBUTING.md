# Contributing

Use the pinned Rust 1.89 toolchain. Run the formatting, clippy and test commands in the README. Keep Rex-dependent tests opt-in, use private servers, and never require an account or paid model. Keep Rust responsible for mechanics and the embedded guide responsible for agent judgment. Check `rex COMMAND --help` on the actual supported version before changing its integration.

Keep discussion respectful and constructive. Avoid sharing customer code, pane transcripts, prompts or credentials in public comments. A private sensitive-report contact has not been selected. Do not post sensitive details publicly. Package and binary releases are blocked on choosing that channel.

Before a release, obtain maintainer approval of the exact source and artifacts, verify dependency licenses, run the isolated Rex suite and the human scenario with two real agents with permission, record the compatibility matrix, and inspect native unfocused Mac tabs. Confirm provider prompt syntax and normal permissions, keyboard input, resize, Ctrl-C, Program Resume and cleanup. Keep `publish = false` until publication is separately authorized. Source pushes, registry publication and binary releases are separate consent decisions.

For each validated target, build a versioned release binary, generate SHA-256 checksums, test installation from a clean account, document rollback to the previous binary, and retain state during uninstall. Do not redistribute Rex, its artwork or provider binaries. CI only checks code; it does not publish or change the user's Rex setup.
