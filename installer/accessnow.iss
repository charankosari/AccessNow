; AccessNow – Windows setup wizard (Inno Setup 6, free: https://jrsoftware.org/isinfo.php)
; Build:  ISCC.exe installer\accessnow.iss          (after `cargo build --release`)
; Output: dist\AccessNow-Setup.exe
;
; Pages: Welcome -> License -> Choose options -> Ready -> Installing (progress, Cloudflare download) -> Finish (Launch)
; Installs per user (no admin prompt) into %LOCALAPPDATA%\AccessNow, the same place `accessnow --install` uses,
; and adds AccessNow to Settings -> Apps so it can be uninstalled normally.

#ifndef AppVer
  #define AppVer "0.1.0"
#endif

[Setup]
AppId={{6F1C2A57-8E3B-4C1D-9A64-ACCE55A0C0DE}
AppName=AccessNow
AppVersion={#AppVer}
AppVerName=AccessNow {#AppVer}
AppPublisher=AccessNow contributors
AppComments=See and control this computer from any browser: phone, tablet or another laptop.
DefaultDirName={localappdata}\AccessNow
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=AccessNow-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\accessnow.ico
WizardImageFile=wizard-large.bmp
WizardSmallImageFile=wizard-small.bmp
WizardSizePercent=110
UninstallDisplayName=AccessNow
UninstallDisplayIcon={app}\accessnow.exe
CloseApplications=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Messages]
WelcomeLabel2=This will install [name/ver] on your computer.%n%nAfterwards you can see and control this computer from any browser – your phone, a tablet or another laptop – from the same Wi-Fi or from anywhere on the internet.%n%nNo account and no payment needed.%n%nClick Next to continue.
SelectTasksDesc=Choose how AccessNow should work. You can change all of this later in the AccessNow window.
FinishedLabel=AccessNow is installed.%n%nOpen it, then press QR next to "Internet" (or "Same Wi-Fi") and scan it with your phone. Enter the ID and password shown in the window.

[Tasks]
Name: "internet"; Description: "Share on the internet, so I can connect from anywhere (free Cloudflare tunnel – no account, no cost)"
Name: "autostart"; Description: "Start AccessNow automatically when I log in to Windows"
Name: "awake"; Description: "Keep this computer awake and unlocked while AccessNow is open"
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\target\release\accessnow.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\AccessNow"; Filename: "{app}\accessnow.exe"
Name: "{userdesktop}\AccessNow"; Filename: "{app}\accessnow.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "AccessNow"; ValueData: """{app}\accessnow.exe"" --minimized"; Tasks: autostart; Flags: uninsdeletevalue
; turning autostart off on a reinstall
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "AccessNow"; Tasks: not autostart; Flags: deletevalue

[Run]
; save the choices from the options page (creates the ID and password)
Filename: "{app}\accessnow.exe"; Parameters: "{code:ConfigArgs}"; StatusMsg: "Saving your settings and creating your ID and password..."; Flags: runhidden waituntilterminated
Filename: "{app}\accessnow.exe"; Description: "Open AccessNow now"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /T /IM accessnow.exe"; Flags: runhidden; RunOnceId: "StopApp"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM cloudflared.exe"; Flags: runhidden; RunOnceId: "StopTunnel"

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\AccessNow\bin"
Type: dirifempty; Name: "{app}"

[Code]
const
  CloudflaredUrl = 'https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.exe';

var
  DownloadPage: TDownloadWizardPage;
  GotCloudflared: Boolean;

function CloudflaredTarget(): String;
begin
  Result := ExpandConstant('{userappdata}\AccessNow\bin\cloudflared.exe');
end;

function ConfigArgs(Param: String): String;
begin
  Result := '--configure-only';
  if WizardIsTaskSelected('internet') then
    Result := Result + ' --tunnel'
  else
    Result := Result + ' --no-tunnel';
  if WizardIsTaskSelected('awake') then
    Result := Result + ' --keep-awake'
  else
    Result := Result + ' --allow-sleep';
end;

function OnDownloadProgress(const Url, FileName: String; const Progress, ProgressMax: Int64): Boolean;
begin
  Result := True;
end;

procedure InitializeWizard();
begin
  DownloadPage := CreateDownloadPage('Getting the internet connection ready',
    'Downloading the free Cloudflare tunnel program (about 55 MB). This happens only once.',
    @OnDownloadProgress);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = wpReady) and WizardIsTaskSelected('internet') and not FileExists(CloudflaredTarget()) then
  begin
    DownloadPage.Clear;
    DownloadPage.Add(CloudflaredUrl, 'cloudflared.exe', '');
    DownloadPage.Show;
    try
      try
        DownloadPage.Download;
        GotCloudflared := True;
      except
        // not fatal: AccessNow downloads it by itself when it starts
        if DownloadPage.AbortedByUser then
          Log('Cloudflare download cancelled')
        else
          SuppressibleMsgBox('Could not download the Cloudflare tunnel now (' + GetExceptionMessage + ').' + #13#10 +
            'That is OK: AccessNow will download it automatically the first time it starts.',
            mbInformation, MB_OK, IDOK);
      end;
    finally
      DownloadPage.Hide;
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  // close a running AccessNow so it can be updated
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /T /IM accessnow.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and GotCloudflared then
  begin
    ForceDirectories(ExtractFileDir(CloudflaredTarget()));
    if not FileCopy(ExpandConstant('{tmp}\cloudflared.exe'), CloudflaredTarget(), False) then
      Log('could not copy cloudflared');
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if SuppressibleMsgBox('Also delete your AccessNow settings (ID and password)?' + #13#10 +
       'Choose No to keep the same ID and password if you install AccessNow again.',
       mbConfirmation, MB_YESNO, IDNO) = IDYES then
      DelTree(ExpandConstant('{userappdata}\AccessNow'), True, True, True);
  end;
end;
