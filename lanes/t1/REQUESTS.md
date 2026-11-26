# Lane t1 requests

1. `adapters/src/model/reasoning-history-normalization.ts` belongs to the model lane (zc-adapters
   model/ is not t1's). Its structural passes are written in polybius `chat_agent::
   normalize_reasoning_history` so that the chat screen sends reasoning back as ZCodium does. When
   the model lane ports that file, the screen should call the port and drop its copy.
2. No dependency, manifest or module file change is needed for slice A.
