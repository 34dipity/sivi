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

---
master: figure
---
# 夜間の変換は日の出の前に終わり、朝の要求を待たせない

![A chart of requests over a day in a white window](assets/screen.svg)

Figure 1. Requests over one day, in thousands per minute.

---
master: hero
---
# 朝の要求を待たせない

![Dusk over a ridge](assets/dusk.svg)

The queue drains before the first visitor arrives

---
master: image-left
---
# 変換の待ち行列を地域ごとに分ける

![The tide at noon](assets/tide.svg)

- 地域の障害を越えない
- 行列の長さで課金する
  - 上限は1日あたり2万件

---
master: image-right
---
# The dashboard shows one line per region

- A gap means that a region stopped
- 色ではなく線の形で見分ける

![A chart of requests over a day in a white window](assets/screen.svg)

---
master: image-full
---
![The tide at noon](assets/tide.svg)

夜明け前の一時間が、最も空いている

---
master: grid-2
---
# Before and after the change

![Dusk over a ridge](assets/dusk.svg)

![A chart of requests over a day in a white window](assets/screen.svg)

---
master: grid-3
---
# Three regions, three curves

![Dusk over a ridge](assets/dusk.svg)

![A chart of requests over a day in a white window](assets/screen.svg)

![The tide at noon](assets/tide.svg)
