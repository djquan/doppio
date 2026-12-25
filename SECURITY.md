# Reporting a security issue

Use [GitHub's private reporting form](https://github.com/djquan/doppio/security/advisories/new) when available. If the form is unavailable, create a **private** repository, invite [@djquan](https://github.com/djquan) as a collaborator, and open an issue there. Keep the report and any follow-up out of public issues, discussions, and pull requests.

## What to include

- The server commit or image tag, the affected client, and its version. `GET /api/v1/status` reports the server version. Images built with `scripts/release.sh` report the Git revision.
- Steps to reproduce the behavior with synthetic accounts and articles, including any relevant reverse proxy settings.
- What someone could read or change, and what access they would need.

Remove setup tokens, invite links, cookies, API tokens, passwords, and identifying details. Do not attach raw logs, mail, library exports, databases, or backups. Coordinate disclosure with the maintainer in the same private channel.

## If a credential was exposed

- **API token.** In the web app, open **Settings > Account > API tokens** and revoke the affected token. Reconnect the client with a new token. Android creates a device token when you sign in.
- **Account password or browser session.** Change the password from a trusted browser under **Settings > Account**. This ends other sessions. API tokens remain valid, so review and revoke them separately.
- **Mailbox app password.** Revoke it with the mail provider. Update the connection under **Settings > Newsletters** with a new app password.

The [IMAP test server](crates/doppio-server/src/test_support/imap.rs) uses a public localhost key and certificate. Never use them in a deployment.
