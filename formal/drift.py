#!/usr/bin/env python3
"""Fail if program code behind the formulas in accounting.py changed since they were checked.

    python3 formal/drift.py            compare
    python3 formal/drift.py --update   record the current code, after re-checking the formulas
"""

import hashlib
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SRC = HERE.parent / "programs/marinade-finance/src"
LOCK = HERE / "drift.lock.json"
FILES = """
calc.rs state/mod.rs state/fee.rs state/liq_pool.rs state/stake_system.rs state/validator_system.rs
instructions/user/deposit.rs instructions/user/deposit_stake_account.rs
instructions/user/withdraw_stake_account.rs instructions/delayed_unstake/claim.rs
instructions/liq_pool/add_liquidity.rs instructions/liq_pool/liquid_unstake.rs
instructions/liq_pool/remove_liquidity.rs instructions/crank/update.rs
instructions/crank/stake_reserve.rs instructions/crank/deactivate_stake.rs
instructions/crank/merge_stakes.rs instructions/crank/create_canonical_stake.rs
instructions/management/emergency_unstake.rs instructions/management/partial_unstake.rs
""".split()
# instructions without formulas; a file in neither list is reported
IGNORED = {"mod.rs"}
IGNORED_DIRS = {"admin"}
NO_FORMULAS = {
    "instructions/crank/finalize_delinquent_upgrade.rs",  # delinquent upgrader is out of scope
    "instructions/management/add_validator.rs",
    "instructions/management/remove_validator.rs",
    "instructions/management/set_validator_score.rs",
}
# a string literal is kept, so that "//" inside one is not taken for a comment
TOKEN = re.compile(r'("(?:\\.|[^"\\])*")|//[^\n]*|/\*.*?\*/|\s+', re.S)


def digest(name):
    code = TOKEN.sub(lambda t: t.group(1) or " ", (SRC / name).read_text())
    return hashlib.sha256(" ".join(code.split()).encode()).hexdigest()


def main():
    current = {f: digest(f) for f in FILES if (SRC / f).exists()}
    if "--update" in sys.argv[1:]:
        LOCK.write_text(json.dumps(current, indent=2) + "\n")
        return 0
    recorded = json.loads(LOCK.read_text())
    problems = [f"changed or missing: {f}" for f in FILES if current.get(f) != recorded.get(f)
                or f not in current]
    for path in sorted((SRC / "instructions").rglob("*.rs")):
        name = path.relative_to(SRC).as_posix()
        if path.name not in IGNORED and path.parent.name not in IGNORED_DIRS:
            if name not in FILES and name not in NO_FORMULAS:
                problems.append(f"new instruction without formulas: {name}")
    print("\n".join(problems) or f"ok: {len(FILES)} files unchanged")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
