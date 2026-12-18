# Security Policy

## Supported Versions

The project is under active development. Security fixes land on `main` and ship in the next
release; there are no maintained release branches, so older releases are not patched.

| Version                                                                                 | Supported |
| --------------------------------------------------------------------------------------- | --------- |
| [Latest release](https://github.com/Lambdasz/Aerial-Analytics-Platform/releases/latest) | ✅        |
| `main` (latest)                                                                         | ✅        |
| Older releases                                                                          | ❌        |

## Reporting a Vulnerability

**Please do not open a public GitHub issue for security vulnerabilities.**

Instead, report it privately using GitHub's private vulnerability reporting feature:

<https://github.com/Lambdasz/Aerial-Analytics-Platform/security/advisories/new>

When reporting, please include:

- The affected component (e.g. a specific Tauri command, a plugin, the capability/ACL configuration).
- The version or commit SHA you tested against.
- Steps to reproduce, and any proof-of-concept if available.
- The potential impact as you understand it.

This project has no dedicated security team, so response times are best-effort. We
will acknowledge reports as soon as we're able and keep you updated as we investigate and fix the
issue.

## Scope

**In scope:**

- The Tauri core application and its Rust `#[tauri::command]` handlers.
- The capability/ACL configuration (`src-tauri/capabilities/default.json`) and how it's applied.
- The plugin boundary (plugin `.zip` installation, subprocess execution, model weight downloads) and
  whether a failing or malicious plugin can affect the stability or security of the core app.
- The plugins published by the project in their own repositories (`Lambdasz/Aerial-Plugin-*`).
- Handling of user-supplied imagery, project files, and any other untrusted input.

**Out of scope:**

- Vulnerabilities in third-party dependencies — please report those directly to the upstream project.
- Issues in third-party plugins that are not distributed as part of this repository.
