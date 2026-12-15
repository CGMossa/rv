# rv

`rv` is a new way to manage and install your R packages in a reproducible, fast, and declarative way. 

## Documentation Site

Documentation site with examples, cookbooks, and more detailed instructions available at: [https://a2-ai.github.io/rv-docs/](https://a2-ai.github.io/rv-docs/)

## quick start/install

```
curl -sSL https://raw.githubusercontent.com/A2-ai/rv/refs/heads/main/scripts/install.sh | bash
rv --version
```

## How it works

`rv` has several top level commands to provide the user with as much flexibility as possible. The two primary commands are:
```
rv plan # detail what will occur if sync is run
rv sync # synchronize the library, config file, and lock file
```

The subsequent actions of these commands are controlled by a configuration file that specifies a desired project state by specifying the R version, repositories, and dependencies the project uses. Additionally, specific package and repository level customizations can be specified.

For example, a simple configuration file:
```toml
[project]
name = "my first rv project"
r_version = "4.4"

# any repositories, order matters
repositories = [
    { alias = "PPM", url = "https://packagemanager.posit.co/cran/latest" },
]

# top level packages to install
dependencies = [
    "dplyr",
    { name = "ggplot2", install_suggestions = true}
]
```

Running `rv sync` will synchronize the library, lock file, and configuration file by installing `dplyr`, `ggplot2`, any dependencies those packages require, and the suggested packages for `ggplot2`. Running `rv plan` will give you a preview of what `rv sync` will do.

Additional example projects with more configurations can be found in the [example_projects](example_projects)  directory of this repository.

## Installation

See the [documentation site](https://a2-ai.github.io/rv-docs/) for installation instructions.

## Usage

See the [documentation site](https://a2-ai.github.io/rv-docs/) for usage guides and configuration reference.

### Local packages built from a subdirectory

A local dependency such as `{ name = "pkg", path = "./local", directory = "R/pkg" }`
can declare its build inputs in `local/R/pkg/.rv-build.toml`:

```toml
include = ["core", "Cargo.toml", "Cargo.lock"]
exclude = ["R/pkg/rust-target"]
```

Use literal paths relative to the dependency root (`local` here). The package
directory is always included. List every additional file or tree used by
build hooks, including inputs outside the package. Exclusions prune a file
or subtree. Missing paths are picked up when they appear. Only regular files
and directories are supported. Paths cannot be absolute or contain `..`.
The package, its DESCRIPTION and the manifest must remain included.

With a manifest, rv stages the selected inputs and records a local digest of
their names, contents and Unix file permission bits. Equal timestamps cannot
hide edits. Touching a file alone leaves the digest unchanged. Existing R
build rules, including `.Rbuildignore`, still apply to the staged sources.
Only exclude files that cannot affect the build. Changes to external tools,
environment variables or files outside this selection require a manual rebuild.

Without the manifest, local builds keep their usual behavior. Adding or removing
it causes a one-time rebuild. This option applies only to local directory
dependencies with a package subdirectory. It does not change the lockfile.

## Contributing

### Getting started

To get started with the development of `rv`, you'll need:

- [Rust](https://rustup.rs/)
- and optionally [Just](https://github.com/casey/just)

After installing Rust, you can build the project by running:

```bash
just run <args>
// or
cargo run --features=cli --release -- ...
```

e.g. `just run sync` or `just run add --dry-run`.

If you'd like to install the current version of the project as a binary, you can run:

```bash
just install
// or
cargo install --path . --features cli,self-update
```

### Unit testing

Run the unit tests with:

```bash
just test
// or
cargo test --features=cli
```

### Snapshot testing

Snapshots require R version 4.5 (see `.github/workflows/ci.yaml` for current CI version).
