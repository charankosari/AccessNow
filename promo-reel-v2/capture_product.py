from pathlib import Path
import shutil, threading, http.server, functools, time
from playwright.sync_api import sync_playwright

ROOT=Path(__file__).resolve().parent
web=ROOT.parent/'web'
demo=ROOT/'site'
demo.mkdir(exist_ok=True)
shutil.copytree(web,demo/'app',dirs_exist_ok=True)
shutil.copy2(web/'index.html',demo/'index.html')
handler=functools.partial(http.server.SimpleHTTPRequestHandler,directory=str(demo))
server=http.server.ThreadingHTTPServer(('127.0.0.1',0),handler)
threading.Thread(target=server.serve_forever,daemon=True).start()
with sync_playwright() as p:
    browser=p.chromium.launch(executable_path='C:/Program Files/Google/Chrome/Application/chrome.exe',headless=True)
    context=browser.new_context(viewport={'width':480,'height':854},device_scale_factor=1,record_video_dir=str(ROOT/'media'/'recordings'),record_video_size={'width':480,'height':854})
    page=context.new_page()
    page.goto(f'http://127.0.0.1:{server.server_port}/',wait_until='networkidle')
    page.screenshot(path=str(ROOT/'media'/'accessnow-empty.png'))
    page.wait_for_timeout(1000)
    page.locator('#devId').press_sequentially('123456789',delay=90)
    page.locator('#devPw').click()
    page.locator('#devPw').press_sequentially('DemoPassword',delay=75)
    page.locator('#remember').check()
    page.mouse.move(240,570)
    page.wait_for_timeout(2000)
    page.screenshot(path=str(ROOT/'media'/'accessnow-ready.png'))
    vid=page.video
    context.close()
    vid.save_as(str(ROOT/'media'/'accessnow-browser.webm'))
    browser.close()
server.shutdown()
print('Captured real browser client with sample credentials. No remote connection was made.')
