//! Owns `xtask ci`: every offline gate CI runs, in CI's order, stopping at the first failure.
//! Covers only what needs no Docker, no network and no database; CI alone still runs `integration`,
//! the `sqlx` offline-cache check, `coverage`, `deny`/`audit`/`supply-chain`, the browser tests in
//! `frontend-browser`, and the Docker/Node/promtool/gitleaks jobs.

use std::process::Command;

/// How a gate runs.
enum Step {
    /// A `cargo` subcommand, in `dir` relative to the workspace root (`""` is the root).
    Cargo {
        dir: &'static str,
        args: &'static [&'static str],
        /// Environment CI sets for this step. A gate that runs CI's command without CI's
        /// environment is not CI's gate: `cargo doc` reports a broken link as a *warning* and
        /// exits 0, so without `RUSTDOCFLAGS=-D warnings` this gate passed on a workspace that
        /// then failed the job of the same name.
        env: &'static [(&'static str, &'static str)],
    },
    /// Called in-process: cargo rebuilds the xtask binary before running it, and on Windows
    /// the running `xtask.exe` is locked, so a gate that shelled back out to it would die with
    /// an access-denied error and report it as a drift failure, which it is not.
    InProcess(fn() -> anyhow::Result<()>),
}

/// One gate: what to run and what to call it when it fails.
struct Gate {
    /// Shown before the step runs, so a long clippy pass is not silent.
    name: &'static str,
    step: Step,
}

/// The offline gates, in the order CI runs them.
const GATES: &[Gate] = &[
    Gate {
        name: "fmt",
        step: Step::Cargo {
            dir: "",
            args: &["fmt", "--all", "--check"],
            env: &[],
        },
    },
    Gate {
        name: "clippy (pedantic, all features)",
        step: Step::Cargo {
            dir: "",
            args: &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--all-features",
                "--",
                "-D",
                "warnings",
            ],
            env: &[],
        },
    },
    Gate {
        name: "test (offline)",
        step: Step::Cargo {
            dir: "",
            args: &["test", "--workspace"],
            env: &[],
        },
    },
    // `--all-targets` silently excludes doc tests; a separate invocation is the only way to run
    // them.
    Gate {
        name: "doc tests",
        step: Step::Cargo {
            dir: "",
            args: &["test", "--workspace", "--doc"],
            env: &[],
        },
    },
    // `cargo test --doc` runs the examples and says nothing about whether a `[`Foo`]` link
    // resolves; only rustdoc's own pass does. `--no-deps` because a dependency's broken link is
    // not ours to fix.
    Gate {
        name: "rustdoc (intra-doc links)",
        step: Step::Cargo {
            dir: "",
            args: &["doc", "--workspace", "--no-deps", "--all-features"],
            env: &[("RUSTDOCFLAGS", "-D warnings")],
        },
    },
    Gate {
        name: "openapi drift",
        // Same deep stack the standalone command uses: this gate runs the generator in *this*
        // process, so it inherits the main thread's platform-default stack otherwise.
        step: Step::InProcess(|| crate::run_with_deep_stack(|| crate::openapi(true))),
    },
    // The nine committed contracts, and the `LABEL` regions the Dockerfile carries by hand. Both
    // are what a deployment pipeline reads to discover an image's configuration surface, and both
    // are hand-unreviewable inside a container build: this is the step where a renamed key shows
    // up as a diff in the pull request that renamed it.
    //
    // Once, not twice: this gate stood here in duplicate, which cost a second walk of nine
    // services and nine `cargo run`s for a verdict already reached.
    Gate {
        name: "config contract drift",
        step: Step::InProcess(|| crate::config_contract::run(crate::workspace_root())),
    },
    Gate {
        name: "repo invariants",
        step: Step::InProcess(|| crate::repo_lint::run(crate::workspace_root())),
    },
    // `web/frontend` is outside the host workspace, so none of the above touches it: not even
    // `cargo fmt --all`, which is why the first gate here exists.
    //
    // It builds two ways from one tree (`web`, the default, and `desktop`), and a check of one
    // proves nothing about the other, so both feature sets are gated. Same set and same order as
    // CI's `frontend` job.
    //
    // The frontend manifest is a package and a workspace root at once, with `crates/inkstone-ui`
    // as a member. Cargo selects only the root package there by default, so every gate names the
    // whole workspace: without it, `inkstone-ui` is never tested, linted or documented.
    Gate {
        name: "frontend fmt",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &["fmt", "--all", "--check"],
            env: &[],
        },
    },
    Gate {
        name: "frontend test",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &["test", "--workspace"],
            env: &[],
        },
    },
    Gate {
        name: "frontend clippy",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
            env: &[],
        },
    },
    Gate {
        name: "frontend rustdoc",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &["doc", "--workspace", "--no-deps"],
            env: &[("RUSTDOCFLAGS", "-D warnings")],
        },
    },
    Gate {
        name: "frontend wasm",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &[
                "check",
                "--workspace",
                "--target",
                "wasm32-unknown-unknown",
                "--all-targets",
            ],
            env: &[],
        },
    },
    Gate {
        name: "frontend desktop test",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &[
                "test",
                "--workspace",
                "--no-default-features",
                "--features",
                "desktop",
            ],
            env: &[],
        },
    },
    Gate {
        name: "frontend desktop clippy",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &[
                "clippy",
                "--workspace",
                "--no-default-features",
                "--features",
                "desktop",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
            env: &[],
        },
    },
    Gate {
        name: "frontend desktop rustdoc",
        step: Step::Cargo {
            dir: "web/frontend",
            args: &[
                "doc",
                "--workspace",
                "--no-deps",
                "--no-default-features",
                "--features",
                "desktop",
            ],
            env: &[("RUSTDOCFLAGS", "-D warnings")],
        },
    },
];

/// Runs every gate, stopping at the first failure.
///
/// # Errors
/// The first gate that fails, named.
pub(crate) fn run(workspace_root: &std::path::Path) -> anyhow::Result<()> {
    // `CARGO` pins the gates to the toolchain running us, not whatever `cargo` resolves to.
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());

    for (i, gate) in GATES.iter().enumerate() {
        println!("[{}/{}] {}", i + 1, GATES.len(), gate.name);
        let outcome = match &gate.step {
            Step::Cargo { dir, args, env } => Command::new(&cargo)
                .args(*args)
                .envs(env.iter().copied())
                .current_dir(workspace_root.join(dir))
                .status()
                .map_err(|e| anyhow::anyhow!("could not run `cargo {}`: {e}", args.join(" ")))
                .and_then(|status| {
                    if status.success() {
                        Ok(())
                    } else {
                        Err(anyhow::anyhow!("cargo {}", args.join(" ")))
                    }
                }),
            Step::InProcess(f) => f(),
        };

        if let Err(e) = outcome {
            anyhow::bail!(
                "gate `{}` failed: {e}\n\n\
                 The gates run in CI's order, so this is almost certainly the one to fix first.",
                gate.name
            );
        }
    }

    println!(
        "\nall {} offline gates passed. Not covered here, and CI still runs them: integration \
         (Docker), sqlx offline-cache (a migrated Postgres), coverage, deny/audit/supply-chain \
         (network), docker, css (Node), observability (promtool), secrets (gitleaks).",
        GATES.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{GATES, Gate, Step};

    /// `cargo test --all-targets` silently excludes doc tests; folding the two gates into one
    /// invocation to save a build would reintroduce that silently.
    #[test]
    fn doc_tests_are_a_gate_of_their_own() {
        let doc = GATES
            .iter()
            .find_map(|g| match &g.step {
                Step::Cargo { args, .. } if args.contains(&"--doc") => Some(*args),
                _ => None,
            })
            .expect("the doc-test gate exists");
        assert!(
            !doc.contains(&"--all-targets"),
            "`--all-targets` excludes doc tests; the two cannot share an invocation"
        );
    }

    /// `cargo test --doc` executes examples and never resolves a `[`Foo`]` link; `cargo doc`
    /// resolves links and runs no example. Neither subsumes the other, so merging them would
    /// silently drop one half.
    #[test]
    fn link_checking_and_doc_tests_are_separate_gates() {
        let doc_gate = GATES.iter().find(|g| match &g.step {
            Step::Cargo { args, .. } => args.first() == Some(&"doc"),
            Step::InProcess(_) => false,
        });
        let (args, env) = match &doc_gate.expect("the rustdoc gate exists").step {
            Step::Cargo { args, env, .. } => (*args, *env),
            Step::InProcess(_) => unreachable!("matched as Cargo above"),
        };
        assert!(
            env.contains(&("RUSTDOCFLAGS", "-D warnings")),
            "`cargo doc` exits 0 on a broken or private intra-doc link and only warns, so without \
             CI's RUSTDOCFLAGS this gate green-lights a workspace CI then rejects"
        );
        assert!(
            args.contains(&"--no-deps"),
            "a dependency's broken link is not ours to fix; the gate must stay `--no-deps`"
        );
        assert!(
            !args.contains(&"--doc"),
            "`cargo doc` and `cargo test --doc` are different commands checking different things"
        );
    }

    /// Not style: it doesn't work. Cargo rebuilds the xtask binary before running it, and on
    /// Windows the running `xtask.exe` is locked, so a gate that shelled back into it would die
    /// with an access-denied error.
    #[test]
    fn no_gate_re_invokes_this_binary() {
        for gate in GATES {
            if let Step::Cargo { args, .. } = &gate.step {
                assert!(
                    !args.contains(&"xtask"),
                    "gate `{}` shells out to xtask; cargo cannot rebuild a running executable",
                    gate.name
                );
            }
        }
    }

    /// Runs on a developer's `PowerShell` and gates a pipeline's `sh`; a shell metacharacter in
    /// an arg would make the gate behave differently per platform.
    #[test]
    fn no_gate_smuggles_a_shell() {
        for gate in GATES {
            if let Step::Cargo { args, .. } = &gate.step {
                for arg in *args {
                    assert!(
                        !arg.contains('|') && !arg.contains('&') && !arg.contains('>'),
                        "`{}` passes `{arg}` — shell metacharacters mean this gate behaves \
                         differently per platform",
                        gate.name
                    );
                }
            }
        }
    }

    /// `web/frontend` is excluded from the host workspace, so `cargo test --workspace` and
    /// `cargo fmt --all` at the root reach none of it, so without these gates nothing would
    /// format, lint or test it.
    ///
    /// Eight: it builds two ways from one source tree, and a gate that only ever compiles the
    /// default `web` feature says nothing about the `desktop` one that `release-please.yaml`
    /// ships to readers. Rustdoc runs under both, because each build documents modules the other
    /// compiles out.
    #[test]
    fn the_frontend_gates_run_in_the_frontend() {
        let frontend: Vec<_> = GATES
            .iter()
            .filter(|g| matches!(&g.step, Step::Cargo { dir, .. } if *dir == "web/frontend"))
            .collect();
        assert_eq!(
            frontend.len(),
            8,
            "the frontend needs fmt, test, clippy, rustdoc and wasm gates, plus test, clippy and \
             rustdoc for the desktop feature set"
        );
        let desktop = frontend
            .iter()
            .filter(|g| matches!(&g.step, Step::Cargo { args, .. } if args.contains(&"desktop")))
            .count();
        assert_eq!(
            desktop, 3,
            "the desktop feature set needs test, clippy and rustdoc"
        );
        let desktop_with_web: Vec<&str> = frontend
            .iter()
            .filter(|g| {
                matches!(&g.step, Step::Cargo { args, .. }
                    if args.contains(&"desktop") && !args.contains(&"--no-default-features"))
            })
            .map(|g| g.name)
            .collect();
        assert_eq!(
            desktop_with_web,
            Vec::<&str>::new(),
            "a desktop gate without `--no-default-features` also enables `web`, the default, and \
             the two features are mutually exclusive"
        );
        let rustdoc_without_flags = frontend
            .iter()
            .filter(|g| {
                matches!(&g.step, Step::Cargo { args, env, .. }
                    if args.first() == Some(&"doc") && !env.contains(&("RUSTDOCFLAGS", "-D warnings")))
            })
            .count();
        assert_eq!(
            rustdoc_without_flags, 0,
            "a frontend rustdoc gate without `RUSTDOCFLAGS=-D warnings` only reports"
        );
        let (rustdoc_desktop, rustdoc_web): (Vec<&&Gate>, Vec<&&Gate>) = frontend
            .iter()
            .filter(|g| matches!(&g.step, Step::Cargo { args, .. } if args.first() == Some(&"doc")))
            .partition(
                |g| matches!(&g.step, Step::Cargo { args, .. } if args.contains(&"desktop")),
            );
        assert_eq!(
            (rustdoc_web.len(), rustdoc_desktop.len()),
            (1, 1),
            "each feature set compiles different code, so each needs exactly one rustdoc gate"
        );
        let root_package_only: Vec<&str> = frontend
            .iter()
            .filter(|g| {
                matches!(&g.step, Step::Cargo { args, .. }
                    if !args.contains(&"--workspace") && !args.contains(&"--all"))
            })
            .map(|g| g.name)
            .collect();
        assert_eq!(
            root_package_only,
            Vec::<&str>::new(),
            "a frontend gate without `--workspace` (`--all` for fmt) skips `inkstone-ui`"
        );
    }
}
