---
title: Queue order
kind: decision
project: beta
tags: [beta, queue]
authors:
  - Test Author
created: 2026-01-01
updated: 2026-01-07
status: active
---

# Queue order

Jobs leave the queue in the order they came. A job that fails goes to the end, whatever the retry limit says.
