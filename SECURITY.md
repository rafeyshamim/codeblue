# Security

Only the latest release gets security fixes.

## Report a problem

Please do not post details in a public issue. Use **Security → Report a
vulnerability** on GitHub.

## What codeblue does to stay safe

- It opens no port and runs no server. It only connects to your mail server and
  to the addresses in your settings.
- It does not need root. As a root service it can only write its own state folder.
- The email password is never in the settings file. It is in a separate file
  (0600), and codeblue refuses a password file that other users can read.
- Emails and websites use TLS with checked certificates. `security = "none"` is
  only accepted for a mail server on the same machine.
- Emails contain process names, never their command lines (those may hold passwords).
  Addresses are shown without passwords and without `?key=…`.
- Your own checks run without a shell and are ended after their time limit.

## Good to know

- Other programs that run as your user can read the password file. Use an app
  password only for codeblue, so you can revoke it alone.
- `[[command]]` runs whatever you write there: keep the settings file writable
  only for you.
- If the whole server dies, it cannot send an email. Use `[heartbeat]` for that.
