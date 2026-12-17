# خلاصه گزارش امنیتی فاز ۱ — Marinade Liquid Staking

**تاریخ:** 2026-12-17 · **کامیت بررسی‌شده:** `5948b2f` (HEAD شاخه `main` مخزن رسمی marinade-finance) · **گزارش کامل:** `audit/PHASE1_MARINADE_SECURITY_REPORT_FA.md`

## نسخه و وضعیت استقرار

- Program ID: `MarBmsSgKXdrN1egZf5sqe1TMai9K1rChYNDJgjq7aD` · Anchor `0.31.1` · Solana `2.3.13`
- نسخه مستقر mainnet ≈ **v2.1.0** (کامیت `3e7c090`، audit شده توسط Neodyme 2026).
- HEAD مخزن شامل تغییرات **مستقرنشده** #98 (کاهش rent — audit شده)، #109 (گارد پاداش epoch) و #110 (حذف `order_unstake`) است؛ **#109 و #110 توسط هیچ audit رسمی پوشش داده نشده‌اند**.

## محدوده Immunefi (تأییدشده از سایت رسمی)

- دارایی در محدوده: مخزن `marinade-finance/liquid-staking-program` · حداکثر پاداش Critical: 250,000 دلار (10٪ وجوه درگیر، کف 50,000) · High: تا 15,000 دلار · PoC الزامی.
- اثرات واجد شرایط: سرقت مستقیم دارایی، انجماد دائمی، insolvency (Critical)؛ سرقت/انجماد بازده ادعا‌نشده، انجماد موقت به‌جز DoS (High).
- خارج از محدوده: best practice، مرکزیت‌گرایی، حملات اقتصادی/حاکمیتی پایه، DoS، تست روی mainnet/public testnet (فقط local fork).

## نتایج

| شدت | تعداد | شناسه |
|---|---|---|
| Critical / High | 0 | — |
| Medium | 1 | MSA-01 |
| Low | 2 | MSA-02، MSA-03 |
| Informational | 4 | MSA-04 تا MSA-07 |

**MSA-01 (Medium, STRONGLY SUSPECTED):** حمله first-depositor/inflation به استخر نقدینگی — `add_liquidity.rs:114` می‌تواند **صفر LP share** با `require_gte!(shares_for_user,1)` غایب mint کند؛ اهدای مستقیم SOL به `liq_pool_sol_leg_pda` مخرج را باد می‌کند. در استخر تهی/تازه قابل سوءاستفاده (سرقت کامل سپرده قربانی)؛ در استخر بالغ mainnet غیراقتصادی.

**MSA-02 (Low):** `min_deposit` پیش‌فرض = 1 lamport؛ سپرده‌های dust صفر mSOL/LP می‌گیرند (`deposit.rs:122`).

**MSA-03 (Low):** بعد از حذف order_unstake، باقی‌مانده overshootِ `delayed_unstake_cooling_down` می‌تواند `stake_reserve` را موقتاً ناکام کند (`state/mod.rs:252`)؛ خودترمیم‌شونده، بدون ازدست‌رفتن دارایی.

**MSA-04 (Low):** کسورات panic-زا روی invariantهای اعتماد (`claim.rs:101`، `update.rs:350/607/683`، `add_liquidity.rs:103`) — در صورت شکستن invariant، DoS دائمی احتمالی؛ جایگزینی با `checked_sub` توصیه شد.

**MSA-05 تا MSA-07 (Informational):** rent حساب‌های stake سپرده‌شده به `operational_sol_account` می‌رسد و مازاد rent قدیمی با کارمزد ۱۰٪ به‌عنوان MEV محاسبه می‌شود؛ وابستگی خروج کاربر به سوییچ `withdraw_stake_account_enabled` (پیش‌فرض false) پس از #110؛ فیلد مرده `delayed_unstake_fee` هنوز قابل تنظیم ولی بی‌مصرف.

## یافته‌های ردشده مهم

نبود گارد epoch-rewards در `update_deactivated` (FALSE POSITIVE — خودِ stake program در پنجره، `withdraw` را رد می‌کند؛ طبق PR #109)، underflow در `merge_stakes` (رفع‌شده در #98)، شمارش دوباره پاداش در update دوباره، بازاستفاده از ticket، جعل PDA، و حمله inflation به خودِ mSOL (غیراقتصادی در مقیاس فعلی).

## محدودیت‌های اعلام‌شده

**هیچ تست Rust/Anchor در این محیط اجرا نشده است** (ابزار toolchain و دسترسی crates.io مسدود). هیچ تراکنشی روی mainnet/testnet ارسال نشده است. PDF گزارش Neodyme (کاهش rent) قابل استخراج متن نبود. وضعیت زنده on-chain مشاهده نشده است. هیچ یافته‌ای با عنوان CONFIRMED اعلام نشده است.

## توصیه‌های اصلی

1. رفع MSA-01 با virtual-share offset یا dead shares + حداقل سهام خروجی.
2. `checked_sub` به‌جای کسورات مستقیم + خطای graceful.
3. فعال‌سازی `withdraw_stake_account_enabled` هم‌زمان با استقرار #110 و شفاف‌سازی `delayed_unstake_fee`.
4. اجرای PoC اجرایی MSA-01 و مجموعه تست‌های localnet پس از #110 در مرحله دوم (۱۰ بخش پرریسک در گزارش کامل رتبه‌بندی شده‌اند).
