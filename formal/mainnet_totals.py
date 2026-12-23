#!/usr/bin/env python3
"""Read-only check that the totals stored on mainnet match the lists they summarise.

accounting.py proves that matching totals stay matching; this checks the starting point.
All accounts are read in one RPC call, so they belong to the same slot.

    python3 formal/mainnet_totals.py [RPC_URL]
"""

import base64
import hashlib
import json
import struct
import sys
import urllib.request

RPC = sys.argv[1] if len(sys.argv) > 1 else "https://api.mainnet-beta.solana.com"
PROGRAM = "MarBmsSgKXdrN1egZf5sqe1TMai9K1rChYNDJgjq7aD"
STATE = "8szGkuLTAux9XMgZ2vtY39jVSowEcpBfFfD8hXSEqdGC"
RESERVE = "Du3Ysj1wKbxPKkuPPnvzQLQh8oMSVifs3jGZjJWXFmHN"
ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def b58(raw):
    n, out = int.from_bytes(raw, "big"), ""
    while n:
        n, r = divmod(n, 58)
        out = ALPHABET[r] + out
    return "1" * (len(raw) - len(raw.lstrip(b"\0"))) + out


def rpc(method, *params):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
    request = urllib.request.Request(RPC, body, {"content-type": "application/json",
                                                 "user-agent": "totals-check"})
    with urllib.request.urlopen(request, timeout=40) as response:
        answer = json.load(response)
    if "error" in answer:
        raise RuntimeError(answer["error"])
    return answer["result"]


def accounts(*keys):
    result = rpc("getMultipleAccounts", keys, {"encoding": "base64", "commitment": "finalized"})
    return result["context"]["slot"], [
        (a["lamports"], base64.b64decode(a["data"][0])) if a else (0, b"") for a in result["value"]
    ]


class Reader:
    def __init__(self, data, at=0):
        self.data, self.at = data, at

    def take(self, fmt):
        value, = struct.unpack_from("<" + fmt, self.data, self.at)
        self.at += struct.calcsize("<" + fmt)
        return value

    def key(self):
        return b58(self.take("32s"))

    def list(self):
        out = {"account": self.key(), "item_size": self.take("I"), "count": self.take("I")}
        self.at += 36  # reserved
        return out


def decode_state(data):
    r, s = Reader(data, 8), {}
    s["msol_mint"] = r.key()
    for name in ("admin", "operational", "treasury"):
        s[name] = r.key()
    r.at += 2
    s["rent"], s["reward_fee_bp"] = r.take("Q"), r.take("I")
    # StakeSystem
    s["stakes"], s["delayed"] = r.list(), r.take("Q")
    r.at += 2 + 8
    s["last_stake_delta_epoch"], s["min_stake"], s["extra_runs"] = r.take("Q"), r.take("Q"), r.take("I")
    # ValidatorSystem
    s["validators"], s["manager"] = r.list(), r.key()
    s["total_score"], s["active"], _ = r.take("I"), r.take("Q"), r.take("B")
    # LiqPool
    s["lp_mint"] = r.key()
    r.at += 3
    s["msol_leg"], s["lp_target"] = r.key(), r.take("Q")
    s["lp_max_bp"], s["lp_min_bp"], s["treasury_cut_bp"] = r.take("I"), r.take("I"), r.take("I")
    s["lp_supply"] = r.take("Q")
    r.at += 16
    for name in ("reserve", "msol_supply", "msol_price", "ticket_count", "tickets"):
        s[name] = r.take("Q")
    r.at += 32  # lent_from_reserve, min_deposit, min_withdraw, staking_sol_cap
    s["emergency"], s["pause_authority"], s["paused"] = r.take("Q"), r.key(), r.take("B")
    s["delayed_fee"], s["withdraw_fee"], s["withdraw_enabled"] = r.take("I"), r.take("I"), r.take("B")
    s["last_move_epoch"], s["moved"], s["max_moved_bp"] = r.take("Q"), r.take("Q"), r.take("I")
    s["upgrader"] = ("IteratingStakes", "IteratingValidators", "Done")[r.take("B")]
    return s


def records(data, layout, fmt):
    size = layout["item_size"]
    return [struct.unpack_from("<" + fmt, data, 8 + i * size) for i in range(layout["count"])]


def main():
    _, [(_, raw)] = accounts(STATE)
    first = decode_state(raw)
    slot, got = accounts(STATE, first["stakes"]["account"], first["validators"]["account"], RESERVE,
                         first["msol_mint"], first["lp_mint"])
    (_, raw), (_, stake_data), (_, validator_data), (reserve_lamports, _), (_, mint), (_, lp) = got
    s = decode_state(raw)
    stakes = records(stake_data, s["stakes"], "32sQQ?B")  # key, lamports, epoch, emergency, status
    validators = records(validator_data, s["validators"], "32sQIQBQ")  # key, active, score, ...
    active = sum(r[1] for r in stakes if r[4] == 1)
    cooling = [r for r in stakes if r[4] == 2]
    print(f"slot {slot}: {len(stakes)} stakes, {len(validators)} validators, upgrader {s['upgrader']}, "
          f"max stake moved {s['max_moved_bp']} bp, paused {bool(s['paused'])}")

    checks = [
        ("total_active_balance = active stake records", s["active"], active),
        ("total_active_balance = validator records", s["active"], sum(v[1] for v in validators)),
        ("emergency_cooling_down = its records", s["emergency"], sum(r[1] for r in cooling if r[3])),
        ("delayed_unstake_cooling_down = its records", s["delayed"], sum(r[1] for r in cooling if not r[3])),
        ("total_validator_score = validator records", s["total_score"], sum(v[2] for v in validators)),
        ("no stake record of unknown status", 0, sum(r[4] == 0 for r in stakes)),
        ("no duplicate stake record", len(stakes), len({r[0] for r in stakes})),
        ("no duplicate validator", len(validators), len({v[0] for v in validators})),
    ]
    bounds = [
        ("reserve holds at least the recorded balance", reserve_lamports, s["reserve"] + s["rent"]),
        ("recorded mSOL supply covers the mint", s["msol_supply"], struct.unpack_from("<Q", mint, 36)[0]),
        ("recorded LP supply covers the mint", s["lp_supply"], struct.unpack_from("<Q", lp, 36)[0]),
    ]
    try:
        disc = b58(hashlib.sha256(b"account:TicketAccountData").digest()[:8])
        tickets = rpc("getProgramAccounts", PROGRAM, {"encoding": "base64", "filters": [
            {"memcmp": {"offset": 0, "bytes": disc}}, {"memcmp": {"offset": 8, "bytes": STATE}}]})
        amounts = [struct.unpack_from("<Q", base64.b64decode(t["account"]["data"][0]), 72)[0] for t in tickets]
        checks += [("circulating_ticket_balance = tickets", s["tickets"], sum(amounts)),
                   ("circulating_ticket_count = tickets", s["ticket_count"], sum(a > 0 for a in amounts))]
    except Exception as error:  # many public RPC nodes refuse this method
        print(f"SKIP tickets, RPC refused: {error}")

    failed = False
    for relation, rows in (("==", checks), (">=", bounds)):
        for name, a, b in rows:
            ok = a == b if relation == "==" else a >= b
            failed |= not ok
            print(f"{'ok  ' if ok else 'FAIL'} {name}: {a} {relation} {b}" + ("" if ok else f"  (off by {a - b})"))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
