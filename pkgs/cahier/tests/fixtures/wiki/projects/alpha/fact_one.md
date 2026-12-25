---
title: Retry limits
kind: fact
project: alpha
tags: [alpha, retry]
authors:
  - vendor/model-1
created: 2026-01-03
updated: 2026-01-03
---

# Retry limits

The client retries a failed request three times, then gives up.

```toml
[client]
retries = 3
```
