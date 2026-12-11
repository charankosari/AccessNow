# AccessNow — AnyDesk hook cut

30-second vertical reel, 1080 × 1920 at 30 fps. The opening says “Have you ever tried AnyDesk?” and immediately shows the official AnyDesk logo and interface. The narrative follows the interruption/reconnect frustration, then introduces AccessNow and its browser client. Hard cuts and real UI typing replace animated graphics. One short real reaction insert is retained.

## Official AnyDesk reference assets

- Logo: https://cdn.document360.io/b94c9ac2-20ec-4c7e-b325-135b0ed113f9/Images/Documentation/anydesk-logo-white-red-footer.png
- Address screenshot: https://cdn.document360.io/b94c9ac2-20ec-4c7e-b325-135b0ed113f9/Images/Documentation/AnyDesk%20ID.png
- Connect screenshot: https://cdn.document360.io/b94c9ac2-20ec-4c7e-b325-135b0ed113f9/Images/Documentation/enter%20ID%20in%20the%20field.png
- Source page: https://support.anydesk.com/docs/quick-start-guide
- Official free-session timeout/restart guidance, checked 2026-12-10: https://support.anydesk.com/docs/what-if-i-need-longer-sessions-time-on-the-free-version

AnyDesk marks identify the product being discussed. Official assets are not stock assets and this reel does not imply AnyDesk endorsement. No universal cutoff duration is claimed. The large “Session ended” typography is an editorial dramatization, not a fabricated AnyDesk error dialog or a recording of an observed timeout.

## AccessNow interface

The browser footage is captured directly from the current project's web client, with sample ID 123456789 and masked demo password. It demonstrates the real form and input flow; it is not a live remote-control session. No real device credentials or personal desktop content appear. Capture code is in capture_product.py. The approved off-white logo is reused.

## Stock inserts

- Two-second reaction, Gustavo Fring: https://www.pexels.com/video/frustrated-man-with-laptop-6290481/
- One-second QR scan, Kampus Production: https://www.pexels.com/video/man-taking-photo-of-the-qr-code-on-the-box-7287306/
- Free commercial stock license: https://www.pexels.com/license/

QR scanning is illustrative stock footage, labeled on screen. The AccessNow flow still requires the password.

## Audio

Conversational AI narration: Parker via ClipForge / Cartesia. Original percussion, bass, and reconnect cues are synthesized in build_v2.py. No third-party music recording is used. The spoken script, source URLs, durations, and final timing are retained in voices.json and timing.json.

## Rebuild

python capture_product.py

python build_v2.py

Requires Pillow, NumPy, Playwright, a local Chrome binary, ffmpeg and ffprobe. Stock inserts are reused from the sibling promo-reel/media folder.
