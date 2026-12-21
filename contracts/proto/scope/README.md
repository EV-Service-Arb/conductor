# scope.v1, vendored

`v1/{ledger,mandates,service_auth}.proto` are copies, byte for byte, of `contracts/proto/scope/v1/` in
[EV-Main/banking](https://github.com/EV-Main/banking) at the commit in [`REV`](REV). The conductor is a client
of banking's ScopeLedger in the scope `sa`: it publishes the token as the scope's unit, reads a person's
balance under their mandate, charges it, and asks for a mandate (`ScopeLedgerService`,
`MandateRequestService`), proving itself with a minted service token (`ScopeAuthService`).

Copied for the reason `../concierge/README.md` gives. Do not edit them here; to move to another banking commit:

```sh
contracts/proto/scope/sync.sh <commit>
```
