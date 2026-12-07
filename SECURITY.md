# Security

Please report vulnerabilities privately through GitHub's "Report a vulnerability"
(Security → Advisories) on this repository, not in public issues. Include what you found,
how to reproduce it, and the version. We'll acknowledge within a few days and keep you
updated until it's fixed.

Raptr runs game servers and their install scripts, edits files and opens network ports on
your machine, so we treat path escapes, command injection, container escapes, the local
control socket and the update channel as high priority.
