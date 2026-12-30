# Contributing to Ptyxis Rust

Ptyxis Rust is an unofficial, independent Rust rewrite of the application
logic of [Ptyxis](https://gitlab.gnome.org/chergert/ptyxis), the GNOME
terminal developed by Christian Hergert and its contributors. It is not
affiliated with or endorsed by the Ptyxis project, its author, or GNOME.

## License

This project is licensed under **GPL-3.0-or-later**, the same license as
upstream Ptyxis. See [COPYING](COPYING) for the full text. By contributing,
you agree that your contribution is licensed under GPL-3.0-or-later.

Every self-written source file carries an SPDX header, for example:

```rust
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Ptyxis Rust contributors
```

Use the collective "The Ptyxis Rust contributors" copyright line; do not add
personal names or email addresses to file headers.

## Licensing and attribution red lines

These rules are not optional. A change that breaks one of them must not be
merged or published until the issue is resolved.

1. **Copied upstream files keep their original headers.** If a file (or a
   substantial part of one) is copied from upstream Ptyxis, preserve its
   original copyright and license header verbatim, per file. Never strip or
   replace an upstream author's copyright line with this project's.
2. **No upstream icons or screenshots.** Do not copy upstream Ptyxis icons,
   logos, or screenshots into this repository, its README, or releases.
   Screenshots of this project's own builds and generic system icons (such
   as `utilities-terminal`) are fine.
3. **No `org.gnome.*` application IDs.** This project must not use an
   application ID in the `org.gnome.*` namespace (upstream uses
   `org.gnome.Ptyxis`). The development ID is `dev.ptyxis.Rust`; any future
   ID change must stay outside `org.gnome.*` and must not imply an official
   GNOME or upstream release.
4. **The result stays GPL-3.0-or-later.** Do not relicense this project, add
   files under an incompatible license, or add dependencies whose license
   is incompatible with GPL-3.0-or-later distribution.
5. **Palettes need a sourcing decision first.** The built-in GNOME palette
   values follow upstream's `src/palettes/gnome.palette`. Before copying
   upstream's palette collection (`src/palettes/*.palette`, roughly 240
   files) in bulk, record an explicit sourcing decision: which files, their
   original headers and attribution, and how they will be kept in sync.
   Individual palette values already in the tree do not set a precedent for
   bulk copying.
6. **No personal information in the repository.** Do not commit personal
   names or handles, personal email addresses, local filesystem paths,
   private hostnames or IP addresses, keys, or tokens — in code, docs,
   commit messages, or commit author/committer identity (see below).

## Publishing checklist (first commit and first push)

The repository owner performs the first commit and push manually. Before
doing so:

1. **Set a privacy-preserving commit identity.** Use the GitHub-provided
   `noreply` email address for the account that will own the repository
   (GitHub → Settings → Emails → "Keep my email addresses private" shows the
   address, of the form `ID+USERNAME@users.noreply.github.com`), and set it
   for this repository only:

   ```bash
   git config user.name "YOUR_GITHUB_USERNAME"
   git config user.email "ID+USERNAME@users.noreply.github.com"
   ```

   Do not use a personal email address; it becomes part of the public
   history and cannot be removed without rewriting it.

2. **Verify build output is ignored.** `.gitignore` excludes `/target`,
   `*.tmp`, and `session.json`. Confirm before staging:

   ```bash
   git check-ignore -v target/release/ptyxis-rust session.json
   git status --short
   ```

   `target/` must not appear in `git status` output.

3. **Review the staged file list by hand.** Stage explicitly and inspect
   what will be committed; do not blindly `git add -A` without reading the
   result:

   ```bash
   git add .gitignore COPYING Cargo.toml Cargo.lock README.md \
     README.zh-TW.md CONTRIBUTING.md data docs scripts src
   git status --short
   git diff --cached --stat
   ```

   Confirm every listed file is intended for publication and contains no
   personal information (red line 6).

4. **Commit, then re-check the recorded identity and contents:**

   ```bash
   git commit -m "Initial commit: Ptyxis Rust phase 1 core"
   git log --format=fuller -1
   git show --stat HEAD
   ```

   The author and committer lines must show the `noreply` address from
   step 1. If they do not, fix the identity and amend **before** the first
   push; after pushing, the identity is public history.

5. **Create the remote repository and push** only after steps 1–4 pass.
   Keep the repository description clear that this is an unofficial
   derivative rewrite, matching the disclaimer at the top of
   [README.md](README.md).
