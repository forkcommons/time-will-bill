# Time Will Bill: user manual

Version 0.1.0

This book is for the people who use Time Will Bill at work. You do not need to know about computers.
The person who looks after the computers can read the [technical guide](TECHNICAL-GUIDE.md).

Words in **bold** are words that you see on the screen. The office, people and clients in the pictures are made up.

**What do you want to do?**

- [Install the program](#1-install-the-program)
- [Sign in](#2-sign-in)
- [Set up your office](#3-set-up-your-office)
- [Add a client and a project](#4-add-a-client-and-a-project)
- [Write down your time](#5-write-down-your-time)
- [Make a bill](#6-make-a-bill)
- [Write down a payment](#7-write-down-a-payment)
- [Fix a wrong bill](#8-fix-a-wrong-bill)
- [Add an expense](#9-add-an-expense)
- [Send a quote](#10-send-a-quote)
- [See how the office does](#11-see-how-the-office-does)
- [Add people](#12-add-people)
- [Send bills by e-mail](#13-send-bills-by-e-mail)
- [Keep your data safe](#14-keep-your-data-safe)
- [Move in from Harvest](#15-move-in-from-harvest)
- [Use your phone](#16-use-your-phone)
- [When something goes wrong](#17-when-something-goes-wrong)

## How it fits together

- A **client** is a person or company that you work for.
- A **project** is one job for a client, for example "Lease review". It has a price per hour or a fixed fee.
- A **task** is a small part of a project, for example "Read the lease". You can leave tasks out.
- A **time entry** is one piece of work: who, when, how long, and what.
- An **invoice** is a bill. The program makes it from your time entries.

## 1. Install the program

You do this one time, on one Windows PC in the office. That PC keeps all the data. The other people do not install
anything. They use their browser.

1. Double-click the setup file, `TimeWillBill-Setup-0.1.0.exe`.
2. Windows asks if the program may make changes. Click **Yes**.
3. Type a name to sign in with, and a password. **Write the password down in a safe place.**
4. Type the name of your office and your money, for example USD.
5. Choose who can use it:
   - **Only this computer** is the safest choice.
   - **Everyone on our office network** lets other people in the office use it too. Choose it only on a network that
     you trust.
6. Wait until setup is done. The program opens in your browser.

You also get a link on the desktop. Use it every day.

**The other people in the office** type the address of your PC in their browser. Setup shows this address on its last
page. The PC must be on.

Your office can also put the program on a Linux server. Then people can use it from home. That is a job for the person
who looks after your computers. See the [technical guide](TECHNICAL-GUIDE.md#3-install-on-linux).

## 2. Sign in

![The sign-in page](images/manual/sign-in.png)

Type your username and password. Click **Sign in**.

- To change your password, click your name at the top right, then **My Profile**, then **Edit Profile**.
- If you change your password, all your other browsers are signed out. This protects you.
- If you forgot your password, ask the owner of the program. The owner opens **Admin > Users**, clicks **Edit** next to
  your name, and types a new password.

This is the first page after you sign in:

![The dashboard](images/manual/dashboard.png)

The menu is on the left. Click a word with a small arrow to open more choices.

## 3. Set up your office

Do this one time, before your first bill. You must be the owner (admin).

1. Open **Admin > Settings**.
2. Look at **Timezone**, **Currency** and **Date Format**. Setup filled them in. Change them if they are wrong.
3. Go down to **Company Branding**. Type your address, phone and e-mail. They are printed on your bills.
4. You can add your logo at the bottom of the page.
5. Go to **Invoice Defaults**. Here you change the text about payment, for example "Payment is due within 30 days".
6. Click **Save Settings**.

**You see too many or too few things in the menu?** Open **Admin > Modules**. A module is a part of the program. A new
office starts with the **Small office** set. Click another set, or switch parts on and off.

![The modules page](images/manual/modules.png)

## 4. Add a client and a project

**A client**

1. Open **Clients & Estimates > Clients**. Click **Create Client**.
2. Type the name and the **Default Hourly Rate**. This is your normal price per hour for this client.
3. Type the address and the e-mail. They are used on the bill.
4. Save.

![A new client](images/manual/client-new.png)

**A project**

1. Open **Projects**. Click **Create Project**.
2. Type a name and choose the client.
3. Leave **Billable Project** on if the client pays for this work.
4. At **How do you bill this project?** choose by the hour or a fixed fee.
5. Save.

![A new project](images/manual/project-new.png)

## 5. Write down your time

There are three ways. Use the one that you like.

**With a clock.** Click **Start Timer** on the first page. Choose the project. Work. Click **Stop & save** when
you are done.

**Later, by hand.** Open **Time > Log time**. Choose the client and the project. Type how long you worked in **Worked
Time**, for example `1:30`. Write what you did in the notes. Click **Log Time**.

![Log time](images/manual/log-time.png)

**A whole week at once.** Open **Time > Track**. Click **Week**. Type the hours in the boxes. The program saves when you
leave a box.

![The week](images/manual/timesheet.png)

To change or delete time, open **Time > Time entries**.

## 6. Make a bill

1. Open **Finance & Expenses > Invoices**. Click **Create Invoice**.
2. Choose the client. The program finds the hours that are not billed yet.
3. Check the dates. Click **Create draft**.

![Step 1 of a bill](images/manual/bill-step-1.png)

A **draft** is a bill that is not final. You can change everything: the words, the hours, the prices. You can add
expenses and other items.

![A draft](images/manual/bill-draft.png)

4. Click **Preview PDF** to see the bill as your client sees it.
5. Do you see a box **Before you issue**? Read it. It tells you what is missing.
6. Click **Mark as issued**. The bill is now final. The lines and amounts are locked, and the hours are marked as
   billed, so you cannot bill them twice.
7. Click **Export PDF** to save or print it, or **Send Email** to send it.

![The bill as a PDF](images/manual/bill-pdf.png)

**Tax.** Type the tax rate in step 1. For two taxes, click **Add a second tax**. Ask your accountant which tax you need.

**The same bill every month?** Open **Finance & Expenses > Recurring Invoices**.

## 7. Write down a payment

1. Open the bill. Click **Record Payment**.
2. The open amount is filled in. If the client paid only a part, type that part.
3. Choose how they paid. Click **Record Payment**.

![A payment](images/manual/payment.png)

The list of invoices shows what is paid, what is open and what is late.

![All bills](images/manual/bills.png)

## 8. Fix a wrong bill

You cannot change the lines of a bill that is issued. This keeps your books honest. Open the bill and click
**Correct**:

- **Credit note** takes off a part of the amount, or all of it.
- **Cancel and reissue** cancels the bill and gives you a new draft with the same lines. You can use it when there is no
  payment on the bill yet.

You can always change the notes, the terms and the due date: click **Notes / Due date**.

## 9. Add an expense

An expense is money that you paid, for example a court fee.

1. Open **Finance & Expenses > Expenses**. Click **New Expense**.
2. Type what it was, the date and the amount.
3. Choose the project or client. Switch on **Billable** if the client must pay it back.
4. You can add a photo or PDF of the receipt.
5. Click **Create Expense**.

![An expense](images/manual/expense.png)

The owner may have to approve it first, under **Expense Approvals**. Then you can put it on a bill.

## 10. Send a quote

A quote (or estimate) tells a client what the work will cost, before you start.

1. Open **Clients & Estimates > Quotes**. Click **Create Quote**.
2. Choose the client. Add lines with the work, the number of hours and the price.
3. Save. Click **Export PDF**, or **Send Email**.

![A quote](images/manual/quote.png)

## 11. See how the office does

Open **Reports**. You see hours, money received and links to more reports. **Profit Report** shows the value of the work
minus the cost of people and expenses. Only the owner sees it. It needs the cost per hour of each person: open
**Admin > Users**, click **Edit**, and fill in **Cost per hour**.

![Reports](images/manual/reports.png)

## 12. Add people

1. Open **Admin > Users**. Click **Create User**.
2. Type a username and a first password of at least 8 letters or numbers.
3. Leave the role on **User** for a normal worker. Choose **Admin** only for a person who may see and change everything.
4. Switch on **Require password change on first login**.
5. Save. Give the name and password to the person.

![A new person](images/manual/user-new.png)

A normal worker sees their own hours. They can write down time for every active project. They also see the names of all clients.
They can open the page of a project only if they made that project. The other project pages show prices, so the program
keeps them closed.

## 13. Send bills by e-mail

You must do this one time. You need the "SMTP" details of your e-mail provider. SMTP is how programs send e-mail. Your
provider's help page has them, or ask the person who looks after your computers.

1. Open **Admin > Email**. Switch on **Send e-mail from this program**.
2. Fill in the server, the port, your username and password, and the sender's address.
3. Click **Save Configuration**.
4. Type your own address under **Send Test Email** and click the button. Look if the message arrives.

![E-mail](images/manual/email.png)

You can also save each bill as a PDF and send it with your normal e-mail program. Then you do not need this page.

## 14. Keep your data safe

The program makes a copy of your data each night, if the PC is on. It keeps the copies for 30 days. The copies are on
the same PC. **If that PC breaks, they are gone too.** So do this each week:

1. Open **Admin > Backups**. Click **Create & Download Backup**.
2. Put the file on a USB stick or another computer. Keep it safe: it holds all your data.

![Backups](images/manual/backups.png)

To put a copy back, click **Go to Restore Page**. This replaces everything with the old copy. Work that you did after
the copy is lost.

**A new version.** Run the new setup file on the same PC. It keeps your data, and makes a copy first.

## 15. Move in from Harvest

This brings your people, clients, projects, tasks, time, expenses, bills and payments from Harvest. It only reads your
Harvest account. It changes nothing there.

![Move in from Harvest](images/manual/move-in.png)

1. Make a backup first. See [Keep your data safe](#14-keep-your-data-safe).
2. In Harvest, open your ID page, then **Developers > Personal access token**. Make a token. A token is a long password
   for one program. You get an **Account ID** and a **Token**.
3. Here, open **Admin > Move in from Harvest**. Paste both. Click **Copy my data**. This can take some time.
4. Click **Check**. Read the report. Nothing is saved yet.
5. If the report is good, click **Bring it in**. Do it when nobody else is working in the program.
6. The people from Harvest cannot sign in yet. Open **Admin > Users**, click **Edit** next to each name, and type a first
   password.
7. Compare some totals with Harvest before you close your account there. You can also download your old bill PDFs.

Days off are shown in the report, but they are not brought in.

> We tested this with made-up data, not yet with a real Harvest account.

## 16. Use your phone

Open the same address in the browser of your phone. The main choices are at the bottom of the screen. **More** opens the
rest.

<img src="images/manual/phone-dashboard.png" alt="The first page on a phone" width="260"> <img src="images/manual/phone-log-time.png" alt="Log time on a phone" width="260">

If the program runs on an office PC, your phone must be on the office Wi-Fi.

## 17. When something goes wrong

| What you see | What to do |
| --- | --- |
| The page does not open | Look if the office PC is on. Restart that PC. The program starts by itself. |
| Other people cannot open it | Setup was on **Only this computer**. Ask the person who looks after your computers. See the [technical guide](TECHNICAL-GUIDE.md#24-port-and-firewall). |
| You forgot your password | Ask the owner. See [Sign in](#2-sign-in). |
| A bill has no hours | Look at the dates in step 1. Look if the project and the time are **billable**. |
| The address on the bill is wrong | Your address: **Admin > Settings**. The client's address: open the client, click **Edit Client**. |
| A part of the menu is gone | The owner can switch it on under **Admin > Modules**. |
| An e-mail does not arrive | Open **Admin > Email** and send a test. |

Still stuck? Write to us on [GitHub](https://github.com/forkcommons/time-will-bill/issues). Do not put names of clients
or other private things there: everybody can read it.
