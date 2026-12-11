# AccessNow promo reel — sources and edit notes

30 seconds, 1080 × 1920, 30 fps. Real stock footage, static text, straight cuts. No animated graphics, generated people, zoom transitions, or Ken Burns motion.

## Stock footage

All four clips were downloaded from Pexels on 2026-12-10. Pexels permits free commercial use and editing under its license: https://www.pexels.com/license/

- Gustavo Fring — frustrated man with laptop: https://www.pexels.com/video/frustrated-man-with-laptop-6290481/
- cottonbro studio — phone and laptop: https://www.pexels.com/video/a-person-using-a-laptop-and-cell-phone-5054433/
- Liza Summer — woman working on laptop: https://www.pexels.com/video/woman-typing-on-laptop-6342233/
- Kampus Production — scanning QR code: https://www.pexels.com/video/man-taking-photo-of-the-qr-code-on-the-box-7287306/

Stock phone screens and QR scanning are illustrative, not a live AccessNow demonstration. Stock performers are not presented as endorsing the app. Retain the license link and source pages with the project.

## Audio and branding

- AI voiceover: Kyle via ClipForge / Cartesia. Scene source URLs and narration are in voices.json.
- Simple electronic beeps and impact cues are synthesized locally. No third-party music is included.
- Approved AccessNow logo: #F2F4F3. The previously supplied transparent PNG is reused.
- Project: https://github.com/charankosari/AccessNow

## Script adjustments

Hook A is used. The countdown changes through hard cuts; the logo appears through a hard cut. Stamps, infinity sign, and price are static. No glitch animation or spinning price tag.

The first pain sequence is a generic dramatization; it does not make a claim about a named competitor. Small copy adjustments make the product claims specific: no session time limit (rather than never disconnecting); scan QR then enter password (rather than implying authentication is skipped); free/open-source/self-hosted (rather than a promise of future pricing); no subscription or app fees (rather than an unverified data/privacy claim). Internet connectivity and hosting can still have their own costs.

The end CTA is shortened to fit the two-second card. The reel cuts from the end card directly back into the countdown when looped.

## Rebuild

Run python build_reel.py from this folder. Requires Python with Pillow and ffmpeg/ffprobe on PATH. Downloaded media and all scene voiceovers are retained in media/. The script writes the MP4, narration WAV, subtitle SRT, and a contact sheet.
