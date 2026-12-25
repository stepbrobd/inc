---
title: Retry limits
kind: fact
project: alpha
tags: [alpha, client]
authors:
  - Test Author
created: 2026-01-01
updated: 2026-01-02
status: active
---

# Retry limits

The client gives up after three attempts.

## Backoff

Each attempt waits twice as long as the one before.
