# Google

r[google.keys-on-accounts]

A Google key or credential that bills on us is used only as a slot of an account in
`nix/google.nix`; every account there has its billing export, read by the conductor and held
by the guard. A gmail's own (its Maps key, its Business Profile client) bills on that gmail's
project.

r[google.guarded]

Every API enabled on a project billed to an account in `nix/google.nix` is either held by a lever
the guard sets before spending happens, or named in that account's `unguarded`. Anything else is
disabled by the guard. An account's hold, set by an admin, names every slice's real money a day and
a month (`allow`); one of all zeros spends only free units and credits. An account without an export
or a hold is used by nothing of ours.

r[google.key-per-call]

A service buys Places only on a key the conductor hands it for one call of an operation stating what
it buys at most, picked for the caller as their own request would be: their GBP's gmail's key, their
other gmails', then the rotation, quoted at the price and refused below it. What the service says it
bought on the rotation's key is charged to the caller.
