# Changelog

What changed in the release being prepared, for the people running it. Only
the current version is kept here: the release pipeline puts this section at
the top of that release's notes, and each earlier release already carries its
own. Anything written here reaches users; development detail belongs in
[docs/STATUS.md](docs/STATUS.md) instead.

**When a shipped profile changes**, say so here and name the rows. An update
never rewrites anything you have changed: a lamp row, a display field, or a
setting such as which panel follows which. Anything still exactly as it was
shipped to you is brought up to the new one for you. A fix to something
you have touched only reaches you if you reset it, and you cannot decide to
unless this says what moved.

## 1.0.0-beta.019

### Security

- **Dependency security updates.** Two libraries the app is built on had
  security advisories published against them (RUSTSEC-2026-0592 in `url`
  and RUSTSEC-2026-0594 in `cookie`), and both are updated to their fixed
  versions. Neither could be reached from the app: it only loads its own
  pages, and the second applies only to systems other than Windows. Every
  change to the code and every release is now checked against the public
  advisory databases before it is tested or built, and a check runs each
  week for advisories newly published against the libraries the app
  already uses.
