# Check the files before you install them

Every release has these two small files next to the setup files:

- `SHA256SUMS` — the list of all release files and their SHA-256 numbers.
- `SHA256SUMS.sig` — a signature on `SHA256SUMS`, made with an SSH signing key.

The signature shows that the list came from the release keeper and was not changed.
The numbers in the list show that each setup file is the exact file that was signed.
The private key is never in this repository and is never on a release page.
Only the public key is given to you, as one line in an `allowed_signers` file.

## 1. Get the public key line

The release keeper sends one line like this (the key is an example shape):

```
twb-release ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA...
```

Save it as a plain file named `allowed_signers` in the folder with the release files.
The first word (`twb-release`) is the identity you use in step 3.

## 2. Check the signature

Linux and macOS, or Git Bash on Windows (OpenSSH `ssh-keygen` is needed):

```bash
cd folder-with-release-files
ssh-keygen -Y verify -f allowed_signers -I twb-release -n file -s SHA256SUMS.sig < SHA256SUMS
```

It must print:

```
Good "file" signature for twb-release with ED25519 key SHA256:...
```

If it prints `BAD signature` or `Could not verify`, stop. Do not install the files.

## 3. Check every file

Linux:

```bash
sha256sum -c SHA256SUMS
```

macOS:

```bash
shasum -a 256 -c SHA256SUMS
```

Windows with Git Bash: use `sha256sum -c SHA256SUMS` in the folder.
Windows with PowerShell only: check each line of `SHA256SUMS` by hand:

```powershell
Get-Content .\SHA256SUMS
Get-FileHash -Algorithm SHA256 -Path .\TimeWillBill-0.1.1-windows-x64-setup.exe
```

The hash from `Get-FileHash` must match the line in `SHA256SUMS`.
A line ending in `: OK` is good. A line ending in `: FAILED` means the file is not the release file. Stop.

You can also run both checks in one step:

```bash
packaging/verify-release.sh allowed_signers twb-release packaging/dist
```

## 4. What the release keeper runs

The keeper makes the list and its signature with their own private key (for example `~/.ssh/twb-release`):

```bash
packaging/sign-release.sh ~/.ssh/twb-release packaging/dist
```

That writes `SHA256SUMS` and `SHA256SUMS.sig`. It does not print or copy the key.
Keep the private key off this repository and off public release pages.
