# گزارش امنیتی فاز ۱ — بررسی برنامه Marinade Liquid Staking

> **زبان گزارش:** فارسی — نام توابع، متغیرها، مسیر فایل‌ها و قطعات کد به زبان اصلی حفظ شده‌اند.
> **تاریخ تهیه:** 2026-12-17
> **محیط کار:** checkout محلی مخزن در `/home/user/liquid-staking-program` روی شاخه `arena/3818b9b8-liquid-staking-program`
> **هشدار صحت:** هیچ تست Rust/Anchor در این محیط اجرا نشده است (ابزار toolchain موجود نبود — بخش «محدودیت‌ها» را ببینید). هیچ ادعایی با عنوان «تست اجراشده» مطرح نشده است.

---

## بخش صفر — اطلاعات پایه و روش‌شناسی

### 0.1 مخزن، شاخه و کامیت

| مورد | مقدار |
|---|---|
| مخزن هدف (رسمی) | `https://github.com/marinade-finance/liquid-staking-program` |
| مخزن در دسترس در محیط | fork/آینه `o0o0okay/liquid-staking-program` (remote: `origin`) |
| شاخه کاری | `arena/3818b9b8-liquid-staking-program` |
| کامیت بررسی‌شده (HEAD) | `5948b2f5f479671070f327d36917ea780c89012f` |
| عنوان کامیت | `[GEN-9808] Remove order_unstake (delayed unstake) instruction (#110)` — تاریخ 2026-12-10 |
| وضعیت تاریخچه محلی | clone کم‌عمق (`shallow`) با یک کامیت؛ برای بازسازی تاریخچه، refهای `main`، `mainnet` و tagهای upstream (`v2.1.0` و غیره) از `github.com/marinade-finance` واکشی شدند |
| انطباق با upstream | کامیت `5948b2f` **دقیقاً HEAD شاخه `main` مخزن رسمی marinade-finance** در لحظه بررسی است (commit signature از طرف `claude` در PRهای اخیر) |

### 0.2 نسخه‌ها و وابستگی‌ها (از `Anchor.toml`، `Cargo.toml`، `programs/marinade-finance/Cargo.toml`)

| مورد | مقدار |
|---|---|
| Anchor | `0.31.1` (پین شده: `anchor-lang = "=0.31.1"`، `anchor-spl = "=0.31.1"`) |
| Solana (در `Anchor.toml`) | `2.3.13` |
| Rust edition | `2021` |
| وابستگی دیگر | `solana-security-txt = "1.1.1"` |
| ویژگی‌های `anchor-spl` | `stake`, `mint`, `token` (بدون default features) |
| پروفایل release | `overflow-checks = true`، `lto = "fat"`، `codegen-units = 1` |
| Program ID (در `lib.rs` و `Anchor.toml`) | `MarBmsSgKXdrN1egZf5sqe1TMai9K1rChYNDJgjq7aD` |
| security.txt | نام «Marinade Liquid Staking»، `source_release: v2.1.0`، آدرس سورس: مخزن marinade-finance |

### 0.3 ساختار پروژه

```
programs/marinade-finance/src/
├── lib.rs                 (277 خط — dispatcher دستورها + check_context)
├── calc.rs                (محاسبات proportional / shares_from_value / value_from_shares)
├── checks.rs              (بررسی‌های mint/token/stake + require_lte/require_lt + guard پاداش epoch)
├── error.rs               (کدهای خطای 6000..6094)
├── events/                (admin, crank, delayed_unstake, liq_pool, management, user)
├── instructions/
│   ├── admin/             (initialize, change_authority, config_lp, config_marinade,
│   │                       config_validator_system, emergency_pause, realloc_stake_list,
│   │                       realloc_validator_list)
│   ├── crank/             (update [update_active/update_deactivated], stake_reserve,
│   │                       deactivate_stake, merge_stakes, create_canonical_stake,
│   │                       finalize_delinquent_upgrade)
│   ├── delayed_unstake/   (claim)            ← order_unstake در کامیت HEAD حذف شده
│   ├── liq_pool/          (add_liquidity, remove_liquidity, liquid_unstake)
│   ├── management/        (add_validator, remove_validator, set_validator_score,
│   │                       emergency_unstake, partial_unstake)
│   └── user/              (deposit, deposit_stake_account, withdraw_stake_account)
└── state/
    ├── mod.rs             (State + PDAs + قیمت mSOL + stake_delta)
    ├── stake_system.rs    (StakeSystem / StakeRecord / StakeList)
    ├── validator_system.rs(ValidatorSystem / ValidatorRecord / ValidatorList)
    ├── liq_pool.rs        (LiqPool + منحنی کارمزد خطی)
    ├── fee.rs             (Fee / FeeCents)
    ├── delayed_unstake_ticket.rs (TicketAccountData)
    ├── delinquent_upgrader.rs    (ماشین حالت مهاجرت delinquent)
    └── list.rs            (لیست‌های با آیتم ثابت — push/get/set/remove)
Docs/                      (Backend-Design.md, DEPLOYMENT.md, audits/)
scripts/                   (prepare-upgrade.sh, verify.sh, verify-buffer.sh)
.github/workflows/         (program-buffer.yml, program-buffer-close.yml)
```

مجموع تقریبی کد برنامه: حدود 7,900 خط Rust.

### 0.4 دستورهای Build و Test (از مستندات مخزن)

- Build استاندارد: `anchor build`
- Build قابل‌تأیید (verifiable): `anchor build -v` (خروجی `target/verifiable/marinade_finance.so`) و سپس `solana program write-buffer`
- تأیید build مستقل: `anchor verify MarBmsSgKXdrN1egZf5sqe1TMai9K1rChYNDJgjq7aD --provider.cluster mainnet` (اسکریپت `scripts/verify.sh`)
- Unit testها (داخل مخزن): `cargo test` — شامل تست‌های `checks.rs` (epoch rewards guard) و `state/list.rs` (تست `remove`)
- تست‌های integration/fuzz: خارج از این مخزن در `marinade-finance/liquid-staking-tests` (طبق PR #109: نسخه localnet با agave 4.2.2، و fuzz با `svm-tests` و Trident) — در این محیط در دسترس نبود.

### 0.5 PDAها و حساب‌های کلیدی (از `state/mod.rs`، `state/liq_pool.rs`، `state/stake_system.rs`، `state/validator_system.rs`)

| حساب | الگوریتم نشانی | Seeds |
|---|---|---|
| `reserve_pda` | PDA | `[state, b"reserve"]` |
| `msol_mint_authority` | PDA | `[state, b"st_mint"]` |
| `liq_pool_sol_leg_pda` | PDA | `[state, b"liq_sol"]` |
| `liq_pool_msol_leg_authority` | PDA | `[state, b"liq_st_sol_authority"]` |
| `liq_pool_lp_mint_authority` | PDA | `[state, b"liq_mint"]` |
| `stake_deposit_authority` (staker) | PDA | `[state, b"deposit"]` |
| `stake_withdraw_authority` (withdrawer) | PDA | `[state, b"withdraw"]` |
| `canonical_stake` (به‌ازای هر ولیدیتور) | PDA | `[state, validator_vote, b"canonical_stake"]` |
| `duplication_flag` (به‌ازای هر ولیدیتور) | PDA | `[state, b"unique_validator", validator_vote]` |
| `stake_list` | create_with_seed | seed=`"stake_list"` از حساب `state` |
| `validator_list` | create_with_seed | seed=`"validator_list"` از حساب `state` |
| `liq_pool_msol_leg` | create_with_seed | seed=`"liq_st_sol"` از حساب `state` |

نکته: `check_context` در `lib.rs` برای همه دستورها هم `program_id` را با `check_id` کنترل می‌کند و هم وجود هر حساب اضافی (`remaining_accounts`) را رد می‌کند (`UnexpectedAccount`) — محافظ خوبی در برابر تزریق حساب.

### 0.6 محدوده رسمی Bug Bounty (Immunefi) — خلاصه تأییدشده

منبع: صفحات `immunefi.com/bug-bounty/marinade/scope/` و `.../information/` (آخرین به‌روزرسانی برنامه: 2026-12-04). این محتوا «داده وب» است و فقط برای اطلاعات خوانده شده است.

**دارایی در محدوده (Asset in scope):**
- `https://github.com/marinade-finance/liquid-staking-program` (از 11 فوریه 2022)

**اثرات واجد شرایط (Impacts in scope):**
| شدت | اثر |
|---|---|
| Critical | سرقت مستقیم هر دارایی کاربر (در حالت سکون یا در گردش) به‌جز بازدهِ ادعا‌نشده |
| Critical | انجماد دائمی دارایی |
| Critical | ورشکستگی/ناسازگاری مالی پروتکل (insolvency) |
| High | سرقت بازدهِ ادعا‌نشده (unclaimed yield) |
| High | انجماد دائمی بازدهِ ادعا‌نشده |
| High | انجماد موقت دارایی‌ها (به‌جز حملات DoS) |

**پاداش‌ها:** Critical تا 250,000 دلار (10٪ دارایی درگیر، با کف 50,000 دلار)؛ High تا 15,000 دلار. پرداخت در mSOL و MNDE. **PoC برای همه شدت‌ها الزامی است.**

**خارج از محدوده:** انتقادات best-practice، داده اوراکل/طرف ثالث، حملات اقتصادی/حاکمیتی پایه (مثلاً 51%)، کمبود نقدینگی، حملات Sybil، **ریسک‌های مرکزیت‌گرایی (centralization)**، حملات نیازمند دسترسی کلیدهای ممتاز، تست روی mainnet یا public testnet (فقط local fork)، DoS علیه سرویس‌ها، و غیره.

**مسائل شناخته‌شده (Known Issues):**
- «Deactive delinquent تنها پس از کامیت `3e7c090` مدیریت می‌شود» (PR #84) — به‌روزرسانی 2026-06-26.

**ممنوعیت‌های تست:** هرگونه تست روی کد مستقر در mainnet یا public testnet ممنوع است؛ تمام تست‌ها باید روی local-fork انجام شود. (این گزارش کاملاً با این محدودیت سازگار بوده است.)

### 0.7 تطبیق نسخه GitHub با نسخه مستقر (پرسش صریح بخش 3)

وضعیت شاخه‌ها (با مقایسه `upstream/main` و `upstream/mainnet`):

- **نسخه مستقر در mainnet** = شاخه `mainnet` (تا `47a002e`) ≈ **v2.1.0** (tag = کامیت `3e7c090`، جولای 2026) — این نسخه در سال 2026 توسط Neodyme بازبینی شده و در README به‌عنوان نسخه deploy‌شده با تراکنش ارتقای مستند معرفی شده است.
- **نسخه HEAD مخزن (مورد بررسی این گزارش)** شامل تغییرات **هنوز مستقرنشده** زیر است:
  1. `d4e2023` (#98) — تغییرات کاهش rent (SIMD-0437) — **audit شده (Neodyme, 2026-10)** ولی طبق README وضعیت استقرار آن `TODO` است («tx: TODO»).
  2. `07ffbf7` (#100) — به‌روزرسانی وابستگی‌ها (RUSTSEC-2026-0204).
  3. `6909edc` (#107) — مهاجرت مکانیکی به anchor 0.31 برای مصرف‌کنندگان Rust.
  4. `b6e463b` (#109) — رد `update_active` در پنجره توزیع پاداش‌های epoch (2026-12-03) — **پس از آخرین audit ادغام شده**.
  5. `5948b2f` (#110) — حذف دستور `order_unstake` (2026-12-10) — **پس از آخرین audit ادغام شده و تاکنون توسط هیچ audit رسمی پوشش داده نشده است**.

**نتیجه:** کد موجود در GitHub (شاخه `main`) با نسخه مستقر mainnet **یکسان نیست**. محدوده Immunefi خودِ مخزن GitHub است، بنابراین یافته‌های کد مستقرنشده نیز قابل گزارش‌اند (به‌ویژه #109 و #110 که هنوز audit نشده‌اند)؛ اما برای ارزیابی «اثر مالی فعلی روی mainnet» باید تفکیک شوند. این تفکیک در هر یافته رعایت شده است.

### 0.8 محدودیت‌های ابزاری این محیط (اعلام صریح)

1. **هیچ toolchain راست/سولانایی در محیط نصب نبود** (`cargo`، `rustc`، `solana`، `anchor` همگی غایب) و دسترسی شبکه به `crates.io` و `static.rust-lang.org` مسدود است؛ بنابراین **امکان build گرفتن یا اجرای هیچ تست Rust/Anchor/شبیه‌سازی محلی وجود نداشت**. هیچ تستی در این گزارش «موفق اجرا شده» اعلام نشده است.
2. فایل PDF گزارش audit کاهش rent (`Docs/audits/2026_10_marinade_rent_reduction_changes.pdf`) به‌دلیل فونت‌های رمزنگاری‌شده (Adobe Identity subset بدون ToUnicode قابل استخراج) و نبود ابزار PDF در محیط، **قابل استخراج متن نبود**؛ فقط وجود و متادیتای آن تأیید شد. محتوای یافته‌های آن audit در این گزارش بازتاب داده نشده است.
3. وضعیت زنده on-chain (مانده pool نقدینگی، تعداد ticketهای باقی‌مانده، تنظیمات فعلی admin) به‌دلیل ممنوعیت تماس با mainnet و نبود RPC قابل دسترسی، **مشاهده نشده**؛ ارزیابی عملی‌بودن برخی حملات بر اساس تحلیل کد و منطق اقتصادی است.
4. تاریخچه git محلی shallow بود؛ با واکشی از upstream بازسازی شد اما بررسی «تک‌تک کامیت‌های قدیمی‌تر از 2023» محدود ماند.

---

## بخش اول — خلاصه مدیریتی

### 1.1 معرفی پروتکل

Marinade یک پروتکل liquid staking روی Solana است: کاربر SOL سپرده می‌کند و معادل آن mSOL دریافت می‌کند که قیمتش با انباشت پاداش استیکینگ هر epoch افزایش می‌یابد. مسیرهای اصلی خروج: (۱) `liquid_unstake` از استخر نقدینگی SOL/mSOL با کارمزد پلکانی، (۲) `withdraw_stake_account` (تحویل مستقیم stake account با کارمزد)، (۳) `claim` برای ticketهای delayed-unstake قدیمی. عملیات crank (استیک‌کردن reserve، غیرفعال‌سازی، به‌روزرسانی پاداش‌ها) permissionless و توسط ربات انجام می‌شود.

### 1.2 نسخه بررسی‌شده

کامیت `5948b2f` (HEAD شاخه `main` مخزن رسمی، تاریخ 2026-12-10) — شامل نسخه مستقر v2.1.0 به‌علاوه چهار تغییر مستقرنشده (#98، #107، #109، #110). جزئیات در بخش 0.7.

### 1.3 وضعیت کلی امنیت

وضعیت کلی: **نسبتاً قوی با ریسک‌های محدود و مشخص**. معماری حسابداری داخلی (`total_virtual_staked_lamports`، `stake_delta`، کانترهای cooling down) منسجم است، بررسی‌های مالکیت/PDA/Signer تقریباً در تمام مسیرها کامل است، roundingها عموماً به نفع پروتکل است و `check_context` جلوی تزریق حساب اضافی را می‌گیرد. سه audit رسمی قبلی (Neodyme و Sec3 در 2023، Neodyme در 2026 برای v2.1.0 و تغییرات rent) بخش عمده منطق مالی را پوشش داده‌اند.

با این حال، **دو تغییر اخیر و اساسی (`#110` حذف order_unstake و `#109` گارد epoch-rewards) پس از آخرین audit ادغام شده‌اند** و سطح حمله جدیدی (بازار استخر نقدینگی تهی، وابستگی خروج کاربر به سوییچ ادمین، رفتار crank در دوره گذار) ایجاد کرده‌اند. مهم‌ترین یافته فنی این فاز، آسیب‌پذیری کلاسیک «first-depositor / inflation» در `add_liquidity` است که در استخرهای تهی/تازه عملاً قابل بهره‌برداری است.

### 1.4 تعداد یافته‌ها به تفکیک شدت

| شدت | تعداد | شناسه |
|---|---|---|
| Critical | 0 | — |
| High | 0 | — |
| Medium | 1 | MSA-01 |
| Low | 2 | MSA-02، MSA-03 |
| Informational | 4 | MSA-04 تا MSA-07 |
| **جمع** | **7** | |

وضعیت تأیید: 0 × CONFIRMED (به‌دلیل نبود امکان اجرای تست — بخش 0.8)، 2 × STRONGLY SUSPECTED، 2 × THEORETICAL، 3 × INFORMATIONAL. یافته‌های ردشده (FALSE POSITIVE) در بخش پنجم آمده‌اند.

### 1.5 مهم‌ترین ریسک‌ها

1. **MSA-01 (Medium):** حمله inflation به اولین سپرده‌گذار استخر نقدینگی — نبود حداقلِ سهام (min shares) یا سهام مجازی (virtual offset) در `add_liquidity`؛ در استخر تهی/تازه، سرقت کامل سپرده قربانی ممکن است.
2. **MSA-06 (Informational اما مهم عملیاتی):** پس از استقرار #110، تنها مسیر خروج بدون‌کارمزد/کم‌ریسک کاربر (`withdraw_stake_account`) پشت سوییچ ادمین (`withdraw_stake_account_enabled`) است که در `initialize` مقدار `false` دارد؛ در صورت فعال‌نشدن، کاربران فقط با پرداخت کارمزد `liquid_unstake` می‌توانند خارج شوند.
3. **MSA-03/MSA-04 (Low):** رفتار گذار crank بعد از حذف order_unstake (`stake_delta` مثبت بزرگ‌تر از موجودی reserve) و زیرعملیات‌های خط‌دار (non-saturating) که در صورت شکستن invariant با panic مواجه می‌شوند نه خطای graceful.
4. ریسک‌های مرکزیت‌گرایی (کلید admin، pause_authority، validator manager) طبق قوانین Immunefi خارج از محدوده پاداش‌اند اما در نقشه سطح حمله ثبت شده‌اند.

---

## بخش دوم — معماری پروتکل

### 2.1 معماری کلی

```flow
کاربر --deposit SOL--> reserve_pda (سپس stake_reserve → stake accountهای ولیدیتورها)
کاربر --deposit_stake_account--> stake account به PDAهای marinade منتقل + mSOL mint
کاربر --liquid_unstake--> استخر نقدینگی (sol_leg) SOL می‌دهد، mSOL می‌سوزاند/به pool می‌دهد
کاربر --withdraw_stake_account--> split از stake account + سوزاندن mSOL (کارمزد به treasury)
کاربر --claim--> ticket قدیمی → SOL از reserve_pda
ربات crank --update_active/update_deactivated--> ثبت پاداش/اسلش + کارمزد پروتکل + همگام‌سازی مجازی
ربات crank --stake_reserve/deactivate_stake--> مدیریت stake_delta (تعادل reserve ↔ cooling down)
```

### 2.2 حساب‌های اصلی و نقش ماژول‌ها

| حساب/ماژول | نقش |
|---|---|
| `State` | وضعیت مرکزی: کانترهای مجازی (`msol_supply`، `available_reserve_balance`)، سیستم‌های stake/validator، liq_pool، کانترهای ticket، سقف‌ها و کارمزدها |
| `reserve_pda` | خزانه SOL غیرمستقیم؛ مقصد سپرده‌ها، مبدأ claim و stake_reserve |
| `msol_mint` + `msol_mint_authority` (PDA) | ضرب/سوزاندن mSOL فقط توسط برنامه |
| `liq_pool` (sol_leg PDA + msol_leg + lp_mint) | استخر تبادل فوری mSOL↔SOL با منحنی کارمزد خطی؛ ضرب LP share |
| `stake_list` / `validator_list` | لیست‌های با آیتم ثابت (به‌روزرسانی دستی داده‌ها با `AccountSerialize` سفارشی) |
| `TicketAccountData` | تعهد delayed-unstake (فقط برای ticketهای باقی‌مانده؛ `claim` پرداخت می‌کند) |
| `DelinquentUpgraderState` | ماشین حالت مهاجرت یک‌باره (IteratingStakes → IteratingValidators → Done) |

### 2.3 مسیرهای مالی (ورود/خروج دارایی)

**A) ورود SOL — `deposit` (`instructions/user/deposit.rs`)**
- ورودی: `lamports` از `transfer_from` (Signer، system-owned).
- محاسبه: `sol_fees = deposit_sol_fee.apply(lamports)`؛ `user_msol_buy_order = calc_msol_from_lamports(lamports - sol_fees)` (خط 122).
- ابتدا تلاش برای «فروش» mSOL از `liq_pool_msol_leg` (بدون کارمزد): `msol_swapped = min(order, msol_leg)`؛ اگر تکمیل 100% باشد کل `lamports` به sol_leg می‌رود؛ در تکمیل جزئی، `sol_swapped = msol_to_sol(msol_swapped)` و بقیه به reserve می‌رود.
- باقی‌مانده به reserve واریز و معادلش mSOL ضرب می‌شود (`on_msol_mint`). سقف `check_staking_cap` فقط روی بخش reserve اعمال می‌شود.
- نکته حسابداری: کارمزد به‌صورت mSOL کمتر ضرب‌شده دریافت می‌شود (سود به دارندگان mSOL/LP).

**B) ورود stake account — `deposit_stake_account`**
- شروط: stake فعال (`deactivation_epoch == u64::MAX`)، بدون lockup، `delegation.stake ≥ min_stake`، `data_len == size_of::<StakeState>()` (خط 119-124)، `lamports` بین `delegation.stake + stake_rent` و `delegation.stake + max(stake_rent, LEGACY_STAKE_RENT_EXEMPT_RESERVE=2_282_880)` (خطوط 128-140).
- سپس authorityهای staker/withdrawer به PDAهای marinade منتقل و رکورد به stake_list افزوده می‌شود؛ mSOL معادل `calc_msol_from_lamports(delegation.stake - fee)` ضرب می‌شود. **rent حساب stake به mSOL تبدیل نمی‌شود** (MSA-05).

**C) خروج فوری — `liquid_unstake`**
- `user_remove_lamports = msol_to_sol(msol_amount)`؛ کارمزد با `linear_fee(after_lamports)` (یا `lp_max_fee` اگر کل نقدینگی خالی شود)؛ `working_lamports_value = msol_to_sol(msol_amount - msol_fee)`؛ انتقال SOL از sol_leg؛ mSOL دریافتی به msol_leg می‌رود و `treasury_cut` از کارمزد به treasury. چک `InsufficientLiquidity` تضمین می‌کند sol_leg هرگز زیر `rent_exempt_for_token_acc` نرود.

**D) خروج stake — `withdraw_stake_account`**
- `sol_value = msol_to_sol(msol_amount)`؛ `split_lamports = sol_value - withdraw_stake_account_fee.apply(sol_value)`؛ شروط `min_withdraw`، `min_stake` و باقی‌مانده `≥ min_stake`؛ split از stake account؛ کارمزد به‌صورت mSOL به treasury منتقل و بقیه سوزانده می‌شود؛ authority حساب split به `beneficiary` داده می‌شود.

**E) ticketهای قدیمی — `claim`**
- شروط: `state_address` درست، `lamports_amount ≠ 0`، موعد (`epoch ≥ created_epoch + 1` + 30 دقیقه از شروع epoch)، و `lamports ≤ reserve_balance - rent_exempt_for_token_acc` (خط 101). سپس کانترهای `circulating_ticket_*` کاهش، ticket بسته و SOL از reserve پرداخت می‌شود.

**F) مسیر crank**
- `update_active`: ثبت پاداش delegation (`delegated_lamports - last_update`) با کارمزد `reward_fee` به‌صورت mint به treasury؛ جارو کردن `extra_lamports` (MEV/مبالغ اضافی) به reserve؛ به‌روزرسانی `msol_price`. گارد `require_epoch_rewards_inactive` (فقط در همین دستور — توجیه در بخش پنجم).
- `update_deactivated`: تسویه حساب‌های deactivating؛ تشخیص «deactivation اجباری delinquent» و انتقال به emergency؛ انتقال کل مانده به reserve و پرداخت rent به `operational_sol_account`؛ حذف رکورد.
- `stake_reserve` / `deactivate_stake`: اجرای `stake_delta` در پنجره انتهای epoch (`slots_for_stake_delta`) با سهمیه‌بندی بر اساس score ولیدیتورها.

### 2.4 Invariantهای مالی استخراج‌شده و وضعیت آن‌ها

| Invariant | محل پیاده‌سازی | وضعیت |
|---|---|---|
| `msol_mint.supply ≤ state.msol_supply` | چک در `deposit`/`deposit_stake_account` + همگام‌سازی در `update` | برقرار؛ در صورت مشاهده mint خارجی، `staking_sol_cap=0` می‌شود |
| `total_virtual_staked_lamports = total_lamports_under_control - circulating_ticket_balance` | `state/mod.rs` | برقرار؛ `saturating_sub` در برابر اسلش |
| `circulating_ticket_balance = Σ ticket.lamports_amount` | افزایش فقط در order_unstake (حذف‌شده)؛ کاهش در claim | با حذف #110 مونوتون کاهشی؛ خطر ناسازگاری آینده رفع شده |
| `available_reserve_balance + rent_exempt_for_token_acc == reserve_pda.lamports()` | assert در `update_active` (خط 439)؛ نگهداری در همه مسیرها | برقرار به‌شرط عدم دستکاری مستقیم lamports (donation فقط real را بالا می‌برد — جهت امن) |
| `delayed_unstake_cooling_down` ↔ رکوردهای Deactivating | افزایش در deactivate_stake، کاهش در update_deactivated | متقارن؛ به‌جز مسیرهای مهاجرت delinquent (با `min` محافظت‌شده) |
| SOL ارزش استخر نقدینگی هرگز کاهش نمی‌یابد (به‌ازای feeها) | طراحی `liquid_unstake`/`deposit` swap | برقرار در سطح کد (به‌جز MSA-01: بازتوزیع ارزش بین LPها در حالت خاص) |
| `total_validator_score` = Σ scoreها | add/remove/set_validator_score | برقرار (عملیات manager) |

---

## بخش سوم — نقشه سطح حمله

### 3.1 نقاط حساس (توابع مالی)

| تابع | ریسک ذاتی |
|---|---|
| `State::calc_msol_from_lamports` / `msol_to_sol` (`state/mod.rs`) | قیمت‌گذاری mSOL؛ هرگونه انحراف → سرقت/ایجاد بدون پشتوانه |
| `proportional` (`calc.rs`) | تقسیم‌های سهم/ارزش؛ rounding باید به نفع پروتکل باشد (هست) |
| `LiqPool::linear_fee` (`state/liq_pool.rs`) | کارمزد خروج فوری؛ سرریز/underflow در `basis_points` |
| `deposit.process` / `add_liquidity.process` | ضرب سهم/توکن بر اساس ارزش مجازی — **سطح حمله MSA-01** |
| `claim.process` | پرداخت از reserve؛ کانترهای ticket |
| `update_active.process` / `update_deactivated.process` | تشخیص پاداش در برابر اسلش/MEV؛ کارمزد پروتکل؛ جارو کردن extra_lamports |
| `withdraw_stake_account.process` | split stake + سوزاندن mSOL + کارمزد treasury |
| `stake_delta` (`state/mod.rs` خط 252) | تصمیم stake/unstake کل سیستم |

### 3.2 ورودی‌های کاربر (untrusted)

- مقادیر `lamports` / `msol_amount` / `tokens` / `msol_amount` در دستورهای کاربری — همگی با boundهای `min_*` و چک‌های موجودی.
- انتخاب حساب‌ها: `mint_to`، `burn_msol_from`، `transfer_sol_to`، `beneficiary` — آزاد ولی با چک mint/owner/authority (`check_token_source_account` مالک یا delegate را می‌پذیرد).
- `validator_index`/`stake_index` — با `get_checked` (تطبیق pubkey) یا `check_stake_amount_and_validator` محافظت می‌شوند.
- حساب‌های `UncheckedAccount` (مثلاً `duplication_flag` در `deposit_stake_account`، `treasury_msol_account`) — در مسیرهای حساس یا مصرف نمی‌شوند یا دستی اعتبارسنجی می‌شوند.

### 3.3 سطح دسترسی‌ها

| نقش | اختیارات | ملاحظه Immunefi |
|---|---|---|
| `admin_authority` | config_marinade/config_lp، change_authority، realloc لیست‌ها | centralization — خارج از محدوده پاداش |
| `pause_authority` | pause/resume (توقف claim و deposit و unstake) | centralization — خارج از محدوده |
| `validator_manager_authority` | add/remove validator، set score، emergency_unstake، partial_unstake، config_validator_system | centralization — خارج از محدوده |
| ربات crank / همه | update_active/update_deactivated/stake_reserve/deactivate_stake/merge_stakes/create_canonical_stake/claim/finalize_delinquent_upgrade | permissionless به‌طور عمدی؛ منطق باید در برابر سوءاستفاده مقاوم باشد (تحلیل شده) |

### 3.4 مسیرهای احتمالی سوءاستفاده (بر اساس این فاز)

1. مسموم‌سازی استخر نقدینگی با donation + سپرده قربانی → سهم صفر (MSA-01).
2. سپرده‌گذاری‌های گِرد (dust) که صفر mSOL/LP می‌گیرند (MSA-02).
3. ایجاد شرایط `delayed_unstake_cooling_down > circulating_ticket_balance` و ناکام‌گذاشتن موقت `stake_reserve` (MSA-03).
4. (ردشده) بهره‌برداری از پنجره توزیع پاداش epoch — توسط گارد #109 و خودِ stake program مسدود است (بخش پنجم).
5. (تئوریک) سرریز `total_validator_score` با scoreهای u32::MAX توسط manager — فقط با کلید ممتاز.

---

## بخش چهارم — یافته‌های امنیتی

---

### MSA-01 — حمله first-depositor / inflation به استخر نقدینگی: دریافت سهم صفر LP در `add_liquidity`

| فیلد | مقدار |
|---|---|
| شناسه | MSA-01 |
| شدت | **Medium** (در استخر تازه/تهی عملاً High؛ در استخر فعلی mainnet با نقدینگی عمیق، غیرعملی) |
| وضعیت تأیید | **STRONGLY SUSPECTED** (مسیر کد قطعی است؛ اجرای PoC زنده به toolchain/local validator نیاز دارد — بخش 0.8) |
| اطمینان تحلیلی | ۸۵٪ |
| دستورهای درگیر | `add_liquidity`، `remove_liquidity`، (کمکی: انتقال مستقیم SOL به `liq_pool_sol_leg_pda`) |
| حساب‌های درگیر | `liq_pool_sol_leg_pda`، `liq_pool_msol_leg`، `lp_mint`، `mint_to` |

**مسیر دقیق فایل و خطوط:**
- `programs/marinade-finance/src/instructions/liq_pool/add_liquidity.rs` — خط 103 (`sol_leg_available_balance`)، خط 105 (`total_liq_pool_value`)، **خط 114** (`let shares_for_user = shares_from_value(lamports, total_liq_pool_value, lp_supply)?;`) و خط 147 (`mint_to(..., shares_for_user)`) — بدون هیچ `require_gte!(shares_for_user, 1)`.
- `programs/marinade-finance/src/calc.rs` — خطوط `shares_from_value`/`proportional`: برای `total_shares > 0` کفِ (`value * total_shares / total_value`) محاسبه می‌شود که **می‌تواند صفر شود**.

**توضیح فنی:** قیمت هر LP share برابر `total_liq_pool_value / lp_supply` است. `total_liq_pool_value` شامل مانده واقعی `sol_leg_pda` (پس از کسر `rent_exempt_for_token_acc`) به‌علاوه ارزش mSOL موجود در `msol_leg` است. از آنجا که هر کسی می‌تواند SOL را مستقیماً به آدرس `liq_pool_sol_leg_pda` (یک حساب system) منتقل کند، یک مهاجم می‌تواند مخرج کسر سهم را بدون افزایش `lp_supply` باد کند. سپس سهم سپرده‌گذار بعدی `floor(v · S / (V + D))` می‌شود که با `D` کافی **صفر** می‌شود و `mint_to(0)` بدون خطا انجام می‌شود.

**Root Cause:** نبود هیچ‌یک از محافظت‌های استاندارد vault در برابر inflation attack: نه سهام مرده (dead shares مانند Uniswap V2)، نه offset سهام مجازی (مانند OZ ERC4626)، نه حداقل سهام خروجی، و `min_deposit` پیش‌فرض فقط `1` lamport (`initialize.rs`).

**سناریوی سوءاستفاده (استخر تهی/تازه):**
1. مهاجم `add_liquidity(1)` → 1 واحد LP (چون `lp_supply == 0` → نسبت 1:1).
2. مهاجم مبلغ `D ≥ v` (اندازه سپرده مورد انتظار قربانی) را با انتقال system مستقیم به `liq_pool_sol_leg_pda` اهدا می‌کند.
3. قربانی `add_liquidity(v)` را صدا می‌زند: `shares = floor(v · 1 / (1 + D)) = 0` → **هیچ LP دریافت نمی‌کند** اما `v` lamport او وارد استخر می‌شود.
4. مهاجم `remove_liquidity(1)` → `proportional(1, sol_leg - R, 1)` = تقریباً `1 + D + v` → **سرقت کامل `v`** (کارمزد تراکنش کم).
5. سرمایه درگیر مهاجم (`1 + D`) در همان چرخه بازمی‌گردد؛ هزینه واقعی فقط کارمزدهای tx است.

**پیش‌نیازها (Preconditions):**
- استخر نقدینگی در وضعیت `lp_supply` بسیار کوچک (استخر تازه راه‌اندازی‌شده، یا پس از خروج کامل LPها) — در state فعلی mainnet با `lp_supply` بزرگ، ساختن `D` کافی برای صفرشدن سهم، سرمایه‌ای چندبرابر کل ارزش استخر می‌خواهد و غیراقتصادی است.
- قربانی `add_liquidity` را پس از مسموم‌سازی صدا بزند (قابل اجرا به‌صورت mempool-watch یا صبر روی state مسموم).

**اثر احتمالی:** سرقت ۱۰۰٪ مبلغ سپرده قربانی (اثر: Direct theft of user funds — در حالت استخر تهی). در استخر بالغ: عدم امکان عملی.

**PoC شبیه‌سازی عددی (جایگزین تست — صرفاً تحلیلی، نه تست Rust):**
با `lp_supply = 1`، `total_value = 1 + D`، سپرده `v = 10 SOL = 10^10` lamport و `D = 10^10`: `shares = floor(10^10 · 1 / (2·10^10 + 1)) = 0`. خروجی `remove_liquidity(1)` = `floor(1 · (1 + 2·10^10) / 1) ≈ 2·10^10 + 1`. سود خالص ≈ `10^10` lamport. این محاسبه با فرمول‌های دقیق `calc.rs` یکسان است؛ **اجرای on-chain آن در این محیط ممکن نبود**.

**راهکار اصلاح:**
1. الگوی offset سهام مجازی: `shares = value · (supply + 10^offset) / (value + 1)` (OZ ERC4626)، یا
2. سوزاندن سهام اولیه (dead shares): در اولین `add_liquidity` حداقل N واحد LP به آدرس غیرقابل‌دسترس mint شود، یا
3. `require_gte!(shares_for_user, MIN_SHARES)` + افزایش `min_deposit` به حداقل معنادار (مثلاً 0.01 SOL) — کاهش ریسک نه رفع کامل.
4. (مکمل) در `remove_liquidity`/`add_liquidity` کفِ سهم/ارزش خروجی را صریح کنید.

**محدودیت‌های تحلیل:** بدون local validator، رفتار runtime (از جمله امکان mint صفر در SPL Token — که بر اساس مستندات SPL مجاز است) تأیید اجرایی نشده؛ احتمال خطای تحلیلی ۱۵٪ برآورد می‌شود.

---

### MSA-02 — سپرده‌گذاری‌های dust که صفر mSOL یا صفر LP می‌گیرند (`min_deposit` پیش‌فرض = 1 lamport)

| فیلد | مقدار |
|---|---|
| شناسه | MSA-02 |
| شدت | **Low / Informational** |
| وضعیت تأیید | STRONGLY SUSPECTED (ریاضیات قطعی کد؛ نیازمند تأیید اجرایی) |
| اطمینان تحلیلی | ۹۰٪ |
| دستورهای درگیر | `deposit`، `add_liquidity` |
| حساب‌های درگیر | `state.min_deposit`، `msol_mint`، `lp_mint` |

**مسیر دقیق:** `instructions/user/deposit.rs` خط 94 (`require_gte!(lamports, self.state.min_deposit, ...)`) و خط 122 (`calc_msol_from_lamports`)؛ `instructions/admin/initialize.rs` (`min_deposit: 1`)؛ همان منطق در `add_liquidity.rs` خط 70.

**توضیح فنی:** با قیمت mSOL بالاتر از 1 (یعنی تقریباً همیشه بعد از اولین epoch پاداش)، `calc_msol_from_lamports(1) = floor(1 · msol_supply / total_virtual) = 0`. سپرده 1 (و گاهی چند) lamport هیچ mSOL ضرب نمی‌کند و lamport به‌صورت اهدا به استخر می‌رسد. در استخر نقدینگی نیز همین رفتار برای مقادیر کوچک برقرار است (زمینه‌ساز MSA-01).

**Root Cause:** نبود کف روی خروجی ضرب (`user_msol_buy_order == 0` باید خطا باشد) + مقدار پیش‌فرض ناکافی `min_deposit`.

**سناریو:** کیف‌پول/ربات با مقادیر dust سپرده بگذارد → از دست رفتن تدریجی مبالغ (خودتحمیلی)؛ در ترکیب با MSA-01 به‌عنوان ابزار مسموم‌سازی ارزان.

**اثر:** از دست رفتن گردی (حداکثر چند lamport هر بار)؛ هیچ دارایی کاربر دیگری در معرض خطر نیست.

**راهکار اصلاح:** `require_gte!(user_msol_buy_order, 1)` و `require_gte!(shares_for_user, 1)` + حداقل‌های معنادار برای `min_deposit`.

---

### MSA-03 — ناکامی گذرا در `stake_reserve` هنگامی که `delayed_unstake_cooling_down > circulating_ticket_balance` (باقی‌مانده overshoot دوره گذار بعد از حذف order_unstake)

| فیلد | مقدار |
|---|---|
| شناسه | MSA-03 |
| شدت | **Low** |
| وضعیت تأیید | THEORETICAL (سناریوی حالت‌های مرزی از روی کد؛ بدون شبیه‌سازی epoch کامل) |
| اطمینان تحلیلی | ۷۰٪ |
| دستورهای درگیر | `stake_reserve`، `deactivate_stake`، `claim`، `state::stake_delta` |
| حساب‌های درگیر | `reserve_pda`، `stake_system.delayed_unstake_cooling_down`، `circulating_ticket_balance` |

**مسیر دقیق:** `state/mod.rs` خط 252 (`stake_delta`: `raw = reserve_usable + delayed_unstake_cooling_down - circulating_ticket_balance`)؛ `instructions/crank/stake_reserve.rs` (انتقال `stake_target` از reserve سپس `on_transfer_from_reserve`)؛ `state/mod.rs` خط 279 (`available_reserve_balance -= amount` با overflow-checks → panic).

**توضیح فنی:** `stake_delta` مقدار `delayed_unstake_cooling_down` (استیک در حال خنک‌شدن که هنوز به reserve نرسیده) را به‌عنوان قابل‌استیک‌شدن می‌شمارد. در مسیر «deactivate کل حساب» در `deactivate_stake` (وقتی باقی‌مانده حساب کمتر از `2 * min_stake` است) کل مبلغ حساب حتی اگر بیشتر از `total_unstake_delta` باشد غیرفعال می‌شود (overshoot عمدی). اگر چنین overshootی رخ دهد، `stake_delta > reserve_usable` می‌شود و `stake_reserve` مبلغی بیشتر از موجودی قابل‌مصرف reserve تلاش به استیک می‌کند: یا انتقال system با `InsufficientFunds` شکست می‌خورد یا `on_transfer_from_reserve` با panic (زیرجریان `overflow-checks=true`) کل تراکنش را برمی‌گرداند. تا رسیدن مبالغ cooling به reserve (حداکثر ~یک epoch)، فراخوانی crank ناموفق می‌ماند.

**ریشه در تغییر #110:** با حذف `order_unstake`، `circulating_ticket_balance` فقط کاهش می‌یابد؛ پنجره‌های `delta < 0` (که cooling تولید می‌کنند) در حال بسته‌شدن هستند و باقی‌مانده‌های overshoot دوره گذار می‌توانند موقتاً `delta` را بزرگ‌تر از reserve کنند.

**پیش‌نیازها:** وجود ticketهای قدیمی باقی‌مانده + یک اتفاق overshoot در deactivate_stake + درخواست stake_reserve در همان بازه.

**اثر:** تأخیر موقت (حداکثر چند اسلات تا یک epoch) در استیک‌شدن ورودی‌های جدید؛ **بدون از دست رفتن یا قفل شدن دارایی** (همه تراکنش‌ها اتمیک rollback می‌شوند؛ پس از رسیدن cooling به reserve، crank خودبه‌خود ادامه می‌یابد).

**راهکار اصلاح:** در `stake_reserve` سقف انتقال را `stake_target.min(available_reserve_balance)` کنید و/یا `stake_delta` را با `min(reserve_usable)` محدود کنید؛ خطاهای حسابداری را به‌جای panic با error مدیریت کنید (به MSA-04 مراجعه کنید).

---

### MSA-04 — زیرعملیات‌های خط‌دار (non-saturating) روی invariantهای اعتماد: panic به‌جای خطای graceful — ریسک DoS دائمی در صورت شکستن invariant

| فیلد | مقدار |
|---|---|
| شناسه | MSA-04 |
| شدت | **Low** (در حالت عادی غیرقابل‌دسترس از بیرون؛ ریسک پایداری/Robustness) |
| وضعیت تأیید | STRONGLY SUSPECTED (کد قطعی؛ دسترس‌ناپذیری مسیرها وابسته به فرض‌های تحلیلی invariant است) |
| اطمینان تحلیلی | ۷۵٪ |
| دستورهای درگیر | `claim`، `update_active`، `update_deactivated`، `add_liquidity`، `remove_liquidity`، `on_transfer_from_reserve` |

**مسیرهای دقیق:**
| خط | عبارت | شرط شکست |
|---|---|---|
| `claim.rs:101` | `reserve_balance - self.state.rent_exempt_for_token_acc` | اگر `reserve_pda` زیر کف rent مجازی برود |
| `update.rs:350-351` و `607` | `lamports - stake_rent_exempt_reserve()?` | اگر مانده stake از rent جاری کمتر شود (مثلاً **افزایش rent** از طریق governance زنجیره) |
| `update.rs:683-684` | `delayed_unstake_cooling_down -= stake.last_update_delegated_lamports` | اگر حسابداری cooling از رکوردها فاصله بگیرد |
| `state/mod.rs:279` | `available_reserve_balance -= amount` | اگر مقدار مجازی از واقعی عقب بماند (مثلاً کاهش دستی `rent_exempt_for_token_acc` توسط ادمین) |
| `add_liquidity.rs:103` | `sol_leg_balance - rent_exempt_for_token_acc` | اگر invariant `sol_leg ≥ rent` بشکند |

**توضیح فنی:** با `overflow-checks = true` در `Cargo.toml`، این کسورات به‌جای خطای `MarinadeError` با **panic** (شکست تراکنش) همراه می‌شوند. اگر روزی یکی از invariantهای فوق (به هر دلیل، از جمله تغییر پارامترهای rent یا ادمین) بشکند، مسیرهای مذکور می‌توانند **برای همیشه** revert شوند: برای مثال اگر `reserve_pda` زیر `rent_exempt_for_token_acc` برود، هم `claim` (پرداخت ticketها — انجماد دائمی دارایی) و هم `update_active` (assert خط 439) برای همیشه قفل می‌شوند. در وضعیت فعلی، تحلیل جریان‌ها نشان می‌دهد این حالت‌ها از بیرون قابل‌دستیابی نیستند (مسیرهای برداشت یا سقف‌دارند یا خودشان بازمی‌گردانند)، اما سطح اطمینان به «غیرقابل‌دسترس بودن» ۱۰۰٪ نیست.

**اثر احتمالی:** در بدترین حالت نظری، انجماد دائمی claim/به‌روزرسانی قیمت (High در همان شرایط خاص)؛ در حالت محتمل، صرفاً شکست تمیز تراکنش‌های معیوب.

**راهکار اصلاح:** جایگزینی همه کسورات بحرانی با `checked_sub`/`saturating_sub` + بازگرداندن `MarinadeError` مشخص؛ افزودن چک‌های early-return به‌جای `assert_eq!` در `update.rs:439`.

---

### MSA-05 — rent حساب‌های stake سپرده‌شده به سپرده‌گذار برنمی‌گردد و به `operational_sol_account` می‌رسد؛ مازاد rent قدیمی به‌عنوان «پاداش» با کارمزد ۱۰٪ محاسبه می‌شود

| فیلد | مقدار |
|---|---|
| شناسه | MSA-05 |
| شدت | **Informational** (رفتار مستند/عامدانه در کامنت‌های کد؛ افشای اقتصادی) |
| وضعیت تأیید | INFORMATIONAL (بر اساس کد؛ رفتار از سال 2023 در mainnet جاری است) |
| دستورهای درگیر | `deposit_stake_account`، `update_active`، `update_deactivated`، `merge_stakes` |
| حساب‌های درگیر | `operational_sol_account`، stake accountهای کاربر |

**مسیر دقیق:** `deposit_stake_account.rs` (mSOL فقط برای `delegation.stake - fee` — rent لحاظ نمی‌شود)؛ `update.rs:350-353` (مازاد `lamports - stake_rent` به‌عنوان `extra_lamports` به reserve می‌رود و `mint_protocol_fees` روی آن کارمزد می‌گیرد)؛ `update_deactivated.rs` (انتقال `rent` به `operational_sol_account`)؛ `merge_stakes.rs` (`returned_stake_rent` به operational).

**توضیح فنی:** کاربری که stake account با rent قدیمی (2,282,880 lamport) سپرده می‌کند، فقط برای بخش delegated مSOL می‌گیرد. در اولین `update_active`، مابه‌التفاوت `2_282_880 - rent_now` به‌صورت `extra_lamports` (همانند MEV) جارو و تا ۱۰٪ آن به‌عنوان کارمزد پروتکل به treasury ضرب می‌شود؛ در حذف نهایی حساب نیز rent جاری به `operational_sol_account` (کیف ربات) منتقل می‌شود. مستندات (`State::operational_sol_account`: «Save bot wallet account here») و کامنت `merge_stakes.rs` این را عامدانه می‌دانند (بازساخت حساب‌های rent برای crank)، اما ممکن است برای کاربران شفاف نباشد.

**اثر:** از دست رفتن ~0.0023 SOL به‌ازای هر stake account سپرده‌شده؛ مبالغ بسیار کوچک ولی تکرارشونده.

**راهکار اصلاح:** سندسازی شفاف برای کاربران (پیام در UI)، یا بازگرداندن rent به کاربر در لحظه سپرده (کسر از mSOL)، یا احتساب rent در ارزش سپرده.

---

### MSA-06 — بعد از حذف `order_unstake` (#110)، تنها مسیر خروج ساختاریافته کاربر پشت سوییچ ادمین `withdraw_stake_account_enabled` است (پیش‌فرض false)

| فیلد | مقدار |
|---|---|
| شناسه | MSA-06 |
| شدت | **Informational / Low** (ریسک عملیاتی-مرکزیت؛ طبق قوانین Immunefi «centralization» خارج از محدوده پاداش است، اما پیش از استقرار #110 حیاتی است) |
| وضعیت تأیید | INFORMATIONAL (قطعی از کد؛ اثر وابسته به تصمیم ادمین) |
| دستورهای درگیر | `withdraw_stake_account`، `config_marinade`، `liquid_unstake`، `claim` |
| حساب‌های درگیر | `state.withdraw_stake_account_enabled` |

**مسیر دقیق:** `instructions/user/withdraw_stake_account.rs` (`require!(self.state.withdraw_stake_account_enabled, WithdrawStakeAccountIsNotEnabled)`)؛ `initialize.rs` (`withdraw_stake_account_enabled: false`)؛ `lib.rs` (کامنت: «use withdraw_stake_account to unstake»).

**توضیح فنی:** پیش از #110، کاربران برای خروج بدون‌slippage از `order_unstake` (ticket با تأخیر چند روزه و بدون کارمزد) استفاده می‌کردند. اکنون این مسیر حذف شده و `withdraw_stake_account` (تحویل مستقیم stake) جایگزین معرفی شده که **پشت فلگ ادمین** است. اگر این فلگ در زمان استقرار #110 فعال نشود (یا بعداً غیرفعال شود)، کاربران فقط می‌توانند با پرداخت کارمزد `liquid_unstake` (تا lp_max_fee=10% در حالت نقدینگی کم) یا انتظار برای ticketهای قدیمی خارج شوند. `pause_authority` نیز می‌تواند حتی `claim` را متوقف کند.

**اثر:** وابستگی کامل خروج کاربران به اعتماد به ادمین/DAO؛ در صورت سهل‌انگاری، «temporary freezing of funds» جمعی.

**راهکار اصلاح:** فعال‌سازی `withdraw_stake_account_enabled` در همان تراکنش ارتقای #110 (یا قبل از آن)؛ مستندسازی الزام در release notes؛ در نظر گرفتن مسیر خروج بدون‌سوییچ برای شرایط اضطراری.

---

### MSA-07 — فیلدهای مرده پس از حذف order_unstake: `delayed_unstake_fee` هنوز در `config_marinade` قابل تنظیم است ولی هیچ‌جا خوانده نمی‌شود

| فیلد | مقدار |
|---|---|
| شناسه | MSA-07 |
| شدت | **Informational** |
| وضعیت تأیید | INFORMATIONAL (در کامنت `state/mod.rs` نیز اعتراف شده: «nothing reads it») |
| دستورهای درگیر | `config_marinade` |
| حساب‌های درگیر | `state.delayed_unstake_fee`، `state.stake_system.last_stake_delta_epoch` |

**توضیح فنی:** `config_marinade` هنوز پارامتر `delayed_unstake_fee` را با سقف `MAX_DELAYED_UNSTAKE_FEE` می‌پذیرد و event صادر می‌کند، اما هیچ خواننده‌ای باقی نمانده است (فقط برای حفظ layout حساب). مشابهاً `last_stake_delta_epoch` فقط نوشته می‌شود. ریسک: پیشنهادهای حاکمیتی/ابزارها ممکن است تصور کنند تغییر این پارامتر اثر دارد (تصمیم‌گیری معیوب) یا مانیتورینگ‌ها هشدار غیرواقعی بدهند.

**راهکار اصلاح:** مستندسازی صریح «غیرفعال» بودن فیلد، حذف پارامتر از API در نسخه آینده، یا بازگرداندن مصرف آن اگر قصد احیای delayed-unstake وجود دارد.

---

## بخش پنجم — یافته‌های ردشده (FALSE POSITIVE)

### R-01 — «`update_deactivated` گارد پاداش epoch (#109) را ندارد» → **FALSE POSITIVE**
ابتدا مشکوک بود که فقط `update_active` با `require_epoch_rewards_inactive` محافظت شده است. طبق PR #109 (بخش «Which instructions need the guard») و رفتار برنامه stake در پنجره توزیع پاداش epoch (SIMD-0118): **خودِ stake program در این پنجره همه دستورها به‌جز `GetMinimumDelegation` را با `StakeError::EpochRewardsActive` (Custom(16)) رد می‌کند**. `update_deactivated` در همه مسیرهای تغییر state یک `withdraw` بی‌قید و شرط دارد، پس بدون گارد هم در پنجره شکست می‌خورد؛ `update_active` فقط در صورت وجود `extra_lamports > 0` CPI دارد، به همین دلیل گارد صریح گرفته است. تست‌های localnet ذکرشده در PR (62/62) این رفتار را تأیید می‌کنند. (عدم توانایی اجرای مستقل این تست در محیط جاری در بخش 0.8 اعلام شده؛ این رد بر اساس شواهد کد + مستندات upstream است.)

### R-02 — «underflow در `returned_stake_rent = stake_rent - extra_delegated` در `merge_stakes`» → **FALSE POSITIVE (رفع‌شده در d4e2023)**
کامیت #98 دقیقاً همین را رفع کرده: چک `require_eq!(source.lamports, source_delegation.stake + stake_rent)` («exact: a surplus could push extra_delegated past stake_rent and underflow») تضمین می‌کند `extra_delegated ∈ {0, stake_rent}` و underflow ممکن نیست.

### R-03 — «به‌روزرسانی دوباره `update_active` در یک epoch → شمارش دوباره پاداش» → **FALSE POSITIVE**
پاداش‌ها delta-محورند (`delegated_lamports - last_update_delegated_lamports`) و `last_update_delegated_lamports` در همان فراخوانی به‌روز می‌شود؛ فراخوانی دوباره delta صفر می‌بیند. کامنت کد («Maybe parallel update artifact») نیز بر همین دلالت دارد.

### R-04 — «بازاستفاده از ticket در `claim`» → **FALSE POSITIVE**
سه لایه محافظت: (۱) `require_neq!(lamports_amount, 0)`، (۲) صفرکردن `lamports_amount` قبل از close، (۳) `close = transfer_sol_to` که حساب را می‌بندد (حساب بسته‌شده discriminator معتبر `TicketAccountData` ندارد). چک `state_address` نیز ticket را به instance درست گره می‌زند.

### R-05 — «جعل PDA / جایگزینی حساب authority» → **FALSE POSITIVE**
همه authorityها با `seeds` + `bump` ذخیره‌شده در `State` (که خودش `Account<State>` با owner=program است) مشروط شده‌اند؛ `check_context` هر حساب اضافی را رد می‌کند؛ `get_checked`ها pubkey رکورد را با حساب دریافتی تطبیق می‌دهند. `duplication_flag` با `find_duplication_flag` در `ValidatorRecord::new` و دوباره در `remove_validator` چک می‌شود.

### R-06 — «محاسبه دوباره کارمزد پروتکل روی همان پاداش در update_active» → **FALSE POSITIVE**
`extra_lamports` (مازاد lamports نسبت به delegation) و `delegation_growth` (رشد delegation) دو دلتای مجزا هستند؛ هر دو مستقل محاسبه و کارمزد جدا می‌گیرند؛ مبلغ دوبار شمرده نمی‌شود.

### R-07 — «حمله inflation به خودِ mSOL (اهدا به reserve_pda)» → **THEORETICAL / غیرعملی در مقیاس فعلی**
مسیر ریاضی مشابه MSA-01 است، اما برای صفرشدن سهم یک سپرده `V` با `msol_supply = S` و ارزش `T`، به اهدای `D > V·S - T` نیاز است. با `S ≈ T` (میلیون‌ها mSOL)، هزینه حمله برای سرقت `V` برابر ~`V·S` (تقریباً کل TVL ضرب‌در نسبت) است؛ مهاجم باید تقریباً تمام mSOL را نیز نگه داشته باشد. غیراقتصادی؛ صرفاً به‌عنوان یادداشت ثبت شد. (گِرد کردن به صفر برای مقادیر dust در MSA-02 آمده.)

### R-08 — «ناتوانی `deactivate_stake`/`stake_reserve` در پنجره epoch-rewards → DoS» → **FALSE POSITIVE (خارج از محدوده)**
این دستورها در پنجره توزیع با خطای stake program شکست می‌خورند؛ این ذات SIMD-0118 است و چند اسلات اول هر epoch ادامه می‌یابد. «DoS» در محدوده Immunefi نیست و تأخیر چنداسلایی محسوب نمی‌شود.

---

## بخش ششم — نقاط نیازمند بررسی بیشتر

1. **اجرای PoC واقعی MSA-01 روی local validator** (agave + anchor 0.31.1): ساخت state تازه، `add_liquidity(1)`، اهدای SOL به `liq_pool_sol_leg_pda`، سپرده قربانی و `remove_liquidity` — برای ارتقای وضعیت به CONFIRMED. (نیازمند محیط با toolchain؛ در این sandbox ممکن نبود.)
2. **محتوای PDF گزارش Neodyme کاهش rent** (`Docs/audits/2026_10_marinade_rent_reduction_changes.pdf`) — استخراج متن در این محیط ممکن نشد؛ باید دید آیا یافته‌های باز مانده‌ای در همان گزارش ثبت شده است.
3. **رفتار دقیق `stake::split` و `merge` زیر SIMD-0437** (rent پویا به‌جای `meta.rent_exempt_reserve` منجمد) روی نسخه‌های مختلف agave/ Core BPF stake program — به‌ویژه سناریوی `LEGACY_STAKE_RENT_EXEMPT_RESERVE` سقفی در `deposit_stake_account` و تأثیر آن بر `extra_lamports`.
4. **وضعیت زنده mainnet:** تعداد/مبلغ ticketهای باقی‌مانده delayed-unstake (برای ارزیابی عملی MSA-03 در دوره گذار)، عمق `liq_pool` و مقدار `withdraw_stake_account_enabled` فعلی.
5. **تأیید رفتار `EpochRewards` در Core BPF stake program** (به‌روزرسانی‌های آتی runtime ممکن است پنجره یا خطای پیش‌فرض را تغییر دهند — R-01 به این وابسته است).
6. **بازبینی مهاجرت `DelinquentUpgrader`:** مسیرهای `is_iterating_stakes`/`is_iterating_validators` در `update_deactivated` (خطوط 648-690) منطق پیچیده `min`-محور دارند که در این فاز به‌صورت ایستا تأیید شد؛ یک fuzz stateful روی این مسیرها توصیه می‌شود.
7. **تست‌های integration خارجی** (`marinade-finance/liquid-staking-tests`) — اجرای مجدد مجموعه 62تایی و fuzz پس از #110 برای تأیید عدم پسرفت.

---

## بخش هفتم — پیشنهادهای امنیتی

1. **رفع MSA-01 (اولویت اول):** افزودن سهام مجازی/offset یا dead shares به `add_liquidity`، به‌همراه `require_gte!(shares_for_user, 1)`؛ مشابهاً `require_gte!(user_msol_buy_order, 1)` در `deposit`.
2. **افزایش `min_deposit` پیش‌فرض** به حداقل اقتصادی (مثلاً 0.01 SOL) و مستندسازی ریسک‌های `min_deposit=1` برای استقرارهای جدید.
3. **پایان‌دادن به کسورات panic-زا:** `checked_sub` با error اختصاصی در `claim.rs:101`، `update.rs:350/607/683`، `add_liquidity.rs:103`، `state/mod.rs:279`؛ جایگزینی `assert_eq!` در `update.rs:439` با چک + `msg!` + resync (یا error).
4. **سقف‌گذاری انتقال در `stake_reserve`:** `stake_target = stake_target.min(available_reserve_balance)` تا crank در دوره گذار (MSA-03) ناکام نماند.
5. **هماهنگی استقرار #110:** فعال‌سازی `withdraw_stake_account_enabled` در همان ارتقا؛ شفاف‌سازی `delayed_unstake_fee` غیرفعال (MSA-07) در مستندات حاکمیتی؛ در نظر گرفتن مکانیزم خروج اضطراری بدون سوییچ ادمین (مثلاً مسیر claim-مانند برای سوزاندن mSOL با تأخیر).
6. **شفاف‌سازی اقتصاد rent** برای `deposit_stake_account` در UI/مستندات (MSA-05).
7. **جمع‌آوری event برای `emergency_unstake`/`partial_unstake`** (TODOهای `events/management.rs`) — رصدپذیری عملیات ممتاز.
8. **افزودن چک اعتبار vote account در `add_validator`** (رفع «CHECK: todo») — جلوگیری از ثبت validator بی‌اعتبار توسط اشتباه manager.
9. **تست‌های property-based درون‌مخزنی برای `proportional`/`shares_from_value`** (صفرنشدن سهم، عدم سرریز، جهت rounding) و fuzz stateful برای ماشین `DelinquentUpgrader`.
10. **بازبینی دوره‌ای invariantهای بخش 2.4** با یک اسکریپت مانیتورینگ on-chain (بدون ارسال تراکنش) — مقایسه `msol_mint.supply` با `state.msol_supply`، مجموع ticketها با `circulating_ticket_balance`، و مانده reserve با فیلد مجازی.

---

## بخش هشتم — برنامه مرحله دوم (۱۰ بخش پرریسک به ترتیب اولویت)

| # | بخش/ماژول | دلیل اولویت |
|---|---|---|
| 1 | `add_liquidity` / `remove_liquidity` / `liquid_unstake` + `state/liq_pool.rs` (ریاضیات سهم و منحنی کارمزد) | MSA-01؛ تنها مسیر سرقت مستقیم شناسایی‌شده؛ نیازمند PoC اجرایی |
| 2 | `claim` + سیستم ticket + تعامل آن با `stake_delta` پس از #110 | مسیر پرداخت بدهی‌های باقی‌مانده؛ کوچک‌ترین اشتباه = قفل یا سرقت وجوه کاربران |
| 3 | `update_active` / `update_deactivated` (پاداش، اسلش، extra_lamports، پنجره epoch-rewards) | قلب قیمت mSOL؛ تغییر اخیر #109 و منطق rent جدید |
| 4 | `withdraw_stake_account` (split + کارمزد + treasury) | جایگزین order_unstake؛ مسیر اصلی خروج آینده کاربران |
| 5 | `deposit_stake_account` (سقف‌های rent، `LEGACY_STAKE_RENT_EXEMPT_RESERVE`، طول داده) | تغییرات #98 با بیشترین ظرافت rent |
| 6 | `stake_reserve` / `deactivate_stake` + `stake_delta` (رفتار overshoot و cooling پس از #110) | MSA-03؛ حسابداری cooling در دوره گذار |
| 7 | `merge_stakes` / `create_canonical_stake` (extra_delegated، returned_stake_rent، انتقال rent بین حساب‌ها) | منطق rent ظریف؛ permissionless بودن merge |
| 8 | ماشین `DelinquentUpgrader` + مسیرهای مهاجرت در `update_deactivated`/`finalize_delinquent_upgrade` | حسابداری min-محور پیچیده؛ خطای آن = ناسازگاری قیمت |
| 9 | `deposit` (سوآپ از liq_pool + مint + کارمزدها) + `calc.rs` rounding | مسیر اصلی ورود؛ MSA-02 |
| 10 | سطح ادمین (`config_marinade`/`config_lp`/`change_authority`/`realloc_*`) + `list.rs` primitives | boundهای پارامترها (مثل `min_stake` بدون سقف بالا)، جایگزینی-با-آخرین در `List::remove` و اثر شاخص‌های crank |

---

## پیوست الف — خلاصه تغییرات کامیت‌های اخیر (برای context یافته‌ها)

| کامیت | عنوان | ماهیت تغییر امنیتی |
|---|---|---|
| `3e7c090` (#84, v2.1.0) | Fix delinquent + depositfee | حذف `redelegate`، افزودن delinquent_upgrader، `create_canonical_stake`، کارمزدهای سپرده — **audit شده (Neodyme 2026)** |
| `d4e2023` (#98) | rent reduction (SIMD-0437) | `stake_rent_exempt_reserve()` پویا، سقف/کف‌های جدید deposit_stake_account، چک طول داده — **audit شده (PDF در Docs/audits)** |
| `b6e463b` (#109) | رد update_active در پنجره پاداش epoch | گارد `require_epoch_rewards_inactive` + error 6094 — **بدون audit رسمی** |
| `5948b2f` (#110) | حذف order_unstake | حذف 125 خط `order_unstake.rs`؛ `claim` و crank دست‌نخورده؛ فیلدهای layout حفظ — **بدون audit رسمی** |

## پیوست ب — فهرست کدهای خطا (مرجع سریع)

`6000..6092` (کدهای تاریخی)، `6093 WrongStakeAccountDataLength`، `6094 EpochRewardsDistributionActive` — فهرست کامل در `programs/marinade-finance/src/error.rs`.

---

*پایان گزارش فاز ۱.*
