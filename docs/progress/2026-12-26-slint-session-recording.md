# Recording requests in a Slint session

[Português (Portugal)](2026-12-26-slint-session-recording.pt-PT.md) · [F22.05–06 and F08.04](https://github.com/croquete1/obdium/issues/449) · [Preview](../../experiments/slint-preview/README.md)

Recording is optional and starts off in every session. Replies can contain a VIN or other personal data. Record only with permission. Use a private folder and keep these plain text files private.

## Capture and storage

1. With an adapter connected and no operation in progress, open **Settings** (Ctrl+6) or **Record requests…**. Read the notice, select **I have permission to record** and choose **Start recording**. These actions send no requests.
2. The header indicates active recording. The count represents complete request and reply pairs. One operation can produce multiple pairs. Check the totals in Settings.
3. Choose **Stop recording**. An operation still in progress can update diagnostics but its reply stays out of the recording. Disconnecting preserves the completed part. The next connection cannot add to it.
4. Choose **Save recording…** and select a new local `.jsonl` file within five minutes. Use a folder that supports hard links. Existing files are preserved. Cancelling or failing to write leaves the in-memory copy available. If verification fails, check the folder before trying again.
5. After verifying the saved contents the application clears the copy in memory. In **Offline recordings** (Ctrl+5), choose **Import request recording…** to reopen the file. To clear it without saving, select **Discard the copy in memory** and **Confirm discard**.

Trying to close the window stops recording and prompts for a decision if there is unsaved data. Close any open file picker first. A process failure can lose data still held only in memory.

## File contents

Recording includes complete, accepted exchanges from the probe, PID inventory, live readings, readiness, trouble codes and freeze frame 00. It preserves request order and replies from multiple ECUs. It excludes initialisation, VIN requests, adapter identification, custom commands, the demo and replay.

The limits are 100,000 entries and 16 MiB including space for conversion to the older JSON array. If a limit is reached or capture is interrupted, the application retains earlier complete groups and shows the reason in the window. Treat that file as a partial recording. The JSON Lines format has no interruption marker or individual reading times. Continuous logging with rotation remains outside this scope.

## Checks without hardware

[Core tests](../../backend/core/src/diagnostic_session/tests/recording.rs) cover both ways of reopening the data, limits, source identity and session isolation. [Window tests](../../experiments/slint-preview/src/core_boundary_tests/session_recording.rs) use synthetic responses, a controlled picker and real temporary files. Physical validation comes last.
