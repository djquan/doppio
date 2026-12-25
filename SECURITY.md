# Reporting a security issue

Use [GitHub's private reporting form](https://github.com/djquan/doppio/security/advisories/new) if available. If you cannot access the form, create an empty **private** GitHub repository, invite [@djquan](https://github.com/djquan) as a collaborator and put the report in a private issue there. Keep the details out of public issues, discussions and pull requests.

Include the affected commit or image tag, the client and server versions, how to reproduce the issue with test data, and what someone could read or change. Mention any reverse proxy or other configuration needed to reproduce the problem.

Remove account details, setup and invitation links, cookies, tokens and passwords. Keep real articles, mail, backups and database files private. Please coordinate disclosure with the maintainer in the same private channel.

The IMAP tests use a public test key and certificate in `crates/doppio-server/src/test_support/`. Never use them for a deployment.
