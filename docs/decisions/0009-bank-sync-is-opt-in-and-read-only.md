# 0009 — Bank sync is opt-in, read-only and reviewed first

**Status:** accepted

## Context

Exporting a statement from every bank by hand is the chore that makes people stop using an app like
this. PSD2 obliges European banks to give licensed providers access to an account when its owner
agrees. An individual cannot call those bank APIs directly, so a provider has to sit in the middle.

That is a real change to ADR 0001: with sync on, movements pass through a third party before they
reach the machine. It can only exist as something the user turns on knowing that.

Checked in Enable Banking's documentation and terms (December 2026):

- Free of charge for "the personal use of private individuals", limited to accounts the user links
  to their own application. No contract needed. The number of linked accounts may be limited.
- Authorisations last what each bank allows, 180 days for most of them.
- Many banks allow four downloads a day when the user is not present, and serve full history for
  about an hour after the authorisation and 90 days afterwards.
- `entry_reference` is documented as immutable; `transaction_id` is not stable. Users of other
  projects report banks that reissue references as well.

## Decision

- **Off by default.** Nothing is sent until the user loads their own key. The endpoint is hard-coded.
- **Movements only.** The consent asks for transactions, not balances, and the client has no payment
  call at all.
- **The user registers the application**, so there is no shared key in a public repository and no
  server of ours.
- **The key is a file next to the database, mode 0600**, not a row in it: a backup of the movements
  does not carry the key. The system keychain was considered; for an app the user builds and signs
  ad hoc it asks for permission again after every build.
- **The way back from the bank is a pasted address.** The provider wants an `https` redirect. A
  local HTTPS server would need a self-signed certificate and a browser warning right after typing
  bank credentials; a hosted page would see the code. With `https://localhost/…` nothing listens,
  the code stays in the address bar and the user pastes it. A random `state` ties it to the
  authorisation that was started here.
- **Only settled entries are stored.** Pending ones change amount, wording and identifier.
- **References speed matching up but do not decide it.** An entry is new only if no unclaimed
  movement with that amount and about that date exists, and each movement answers for one entry.
- **The first download of each account is reviewed**, like a statement: what is new, what was there,
  and whether it agrees with the bank's running balance when it sends one.
- **Once a day, while the app is open.** No background agent: nothing is lost by waiting, because
  the next download overlaps the previous one.
- **PSU headers are not sent.** They state that the user is present and lift the bank's limits, but
  need the user's public IP address, which would take one more network call to find out.

## Consequences

- Statement import stays as it was, and is the way in for banks the provider does not cover.
- Settled-only means a purchase shows up a day or two late.
- Two different movements with the same amount within three days can still be confused if only one is
  known to the app and it came from a statement or was typed by hand. The review points at the
  dates where that could happen.
- The free tier can change. Nothing else in the app depends on it.
