# Changelog

## Unreleased

- Headers and `SEC_MS_GEC_VERSION` match Edge 159 (`1-159.0.4402.55`).
- `voices_url` can point at `https://api.msedgeservices.com/tts/cognitiveservices/voices/list`, the voice list Edge 159 uses; it answered 403 because it reads the token from `Ocp-Apim-Subscription-Key`. The default stays on `speech.platform.bing.com`.

## 0.1.0

- First release, ported from the Node.js package `@andresaya/edge-tts` at the feature level of its 1.9.1: synthesis, streaming, `generate`, word and sentence boundaries, SRT and WebVTT subtitles, voices with a 10 minute cache, client options, typed errors with the reason the service gives for refusing a request, clock correction, and the `edge-tts` command.
