# Time Will Bill

**Track your time. Send the bill. Keep your data.**

Version 0.1.0 · Free software ([GPL-3.0](LICENSE)) · Made by [Fork Commons](https://github.com/forkcommons)

Time Will Bill is for small offices that bill for their time: lawyers, accountants, designers and advisers. You write
down your hours, the program makes the bill, and you see who has paid. It runs on your own computer. There is no price
per person, and nobody else holds your data.

![The first page of Time Will Bill](docs/images/manual/dashboard.png)

> **Status:** 0.1.0 is our first version. It is not released yet. We tested it with made-up offices, not yet in a real
> business. Keep your old program until you have checked your own numbers.

## What it does

- **Time:** a clock, a form, or a whole week at once. It also works in the browser of your phone.
- **Bills:** made from the hours that are not billed yet. By the hour or for a fixed fee, with one or two taxes.
- **Payments, credit notes, repeat bills, expenses and quotes.**
- **Reports:** hours, open bills, and profit for each project.
- **Move in from Harvest:** a page that copies your data, checks it, and brings it in.
- **Private:** no usage statistics unless you switch them on.

## Choose your way

| You have | What to do |
| --- | --- |
| A Windows PC in the office | Run the setup file. One PC keeps the data, the others use a browser. [How to install](docs/USER-MANUAL.md#1-install-the-program) |
| A Linux server, rented or in the office | Run one setup script. It gives you a web address with HTTPS, or works behind a Cloudflare tunnel. [How to install](docker/server/README.md) |

There is no Mac program. On a Mac, use the browser and put the program on a Windows PC or a Linux server.

## Read more

| Book | For |
| --- | --- |
| [User manual](docs/USER-MANUAL.md) | Everybody in the office. Simple steps with pictures. |
| [Technical guide](docs/TECHNICAL-GUIDE.md) | The person who looks after the computers: install, update, backup, e-mail, sign-in, security. |
| [Architecture](docs/ARCHITECTURE.md) | Programmers: how the parts work together. |
| [What changed](CHANGELOG.md) | Each version. |
| [All documents](docs/README.md) | The full list. |

## For programmers

Time Will Bill is a Flask program in Python 3.11, with SQLite on Windows and PostgreSQL on Linux.

```bash
pip install -r requirements.txt -r requirements-test.txt
npm install && npm run build:assets
pytest
```

Start with [Architecture](docs/ARCHITECTURE.md) and [Contributing](CONTRIBUTING.md). Found a security problem? Do not
write it in a public issue. See [SECURITY.md](SECURITY.md).

## Where it comes from

Time Will Bill is a changed version of [TimeTracker](https://github.com/DRYTRIX/TimeTracker) 5.25.0 by Dries Peeters
(DryTrix). We thank them for it. Fork
Commons started changing it in December 2026. The [change list](CHANGELOG.md) says what is different. DryTrix does not
make or support Time Will Bill.

Harvest is a trademark of its owner. Time Will Bill is not made, checked or approved by the makers of Harvest.
