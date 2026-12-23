# Privacy and terms

MoneyWatcher is a desktop application that each person runs on their own computer, for their own
accounts. There is no MoneyWatcher service: its author does not receive, store or see anybody's data.

## What is stored

- Your movements, categories and settings, in a SQLite file in your user directory.
- If you use bank sync: a private key file, readable only by your user; the name of each connected
  bank; the session identifier and expiry date of each permission; and, for each bank account, its
  product name, the last four digits of its number and an identifier that cannot be read back.

Bank credentials are never typed into, sent to or stored by the application.

## What leaves your computer

Nothing by default. Three features can use the network, each one only after you turn it on:

- **Bank sync** asks [Enable Banking](https://enablebanking.com) for the movements of the accounts
  you authorised. Enable Banking Oy is a licensed account information provider and handles that data
  under its own [privacy notice](https://enablebanking.com/privacy). Access is read-only.
- **The assistant** sends descriptions, counterparties and amounts to the model you configure, which
  by default runs on your own computer.
- **The merchant lookup** sends the name of a shop to DuckDuckGo and Wikipedia.

There is no telemetry, analytics or crash reporting.

## Stopping and deleting

In Settings, *Desconectar* withdraws the permission for one bank and *Olvidar clave y bancos*
withdraws all of them and deletes the key. You can also withdraw a permission from your bank's site.
Deleting the application's data directory removes everything else.

## Terms

The software is provided under the [MIT license](../LICENSE), as is and without warranty. Bank sync is
meant for private individuals reading their own accounts.
