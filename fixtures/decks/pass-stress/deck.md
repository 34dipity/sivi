---
title: 配信基盤の四半期レビュー
author: Platform team
date: 2026-12-18
lang: ja
default_master: bullets
---
master: title
---
# 配信基盤の四半期レビュー

三か月で変えたことと、次の三か月で測ること

---
master: section
---
# 計測の結果を読む

---
# 待ち時間の中央値は半分になったが、上位1%の遅延は三か月前とほとんど変わらなかった

- 画像の変換を要求の外へ移した
  - 待ち行列は最大で40秒まで伸びる
  - 失敗した変換は`retry`の後に**通知する**
- Cache hits rose from 61% to *88%*
  - The rest come from signed URLs
- ==上位1%==は[保存先](https://example.com/storage)の応答で決まる

---
master: comparison
---
# Two regions answer in different times

## 東京

- 中央値は42ミリ秒で、三か月前の半分
- 変換は要求の外で終わる

## Frankfurt

- The median stays at 96 ms
- Every miss crosses an ocean

---
master: blank
---
| 地域 | 要求の数 | Median | p99 | 変更後の状態 |
| --- | ---: | ---: | ---: | :---: |
| 東京 | 1,284,003 | 42 ms | 910 ms | 改善 |
| 大阪 | 402,118 | 47 ms | 884 ms | 改善 |
| Frankfurt | 377,540 | 96 ms | 1,420 ms | 変化なし |
| São Paulo | 58,201 | 131 ms | 2,075 ms | 変化なし |

---
master: code
---
# The queue takes the nearest deadline first

```rust
fn next(queue: &mut Vec<Job>, now: Instant) -> Option<Job> {
    trace!("期限の近い仕事から取り出す");
    let position = queue
        .iter()
        .enumerate()
        .filter(|(_, job)| job.ready_at <= now)
        .min_by_key(|(_, job)| job.deadline)?
        .0;
    Some(queue.swap_remove(position))
}
```

---
master: quote
---
> 速い応答は機能の一つであり、遅い応答は故障の一つである。測らない数字は、良くも悪くもならない。

運用の手引き、第2章

---
master: statement
---
42%
