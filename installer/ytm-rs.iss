; Inno Setup script for Aeri. The app was called ytm-rs before: its exe, its folder in
; %APPDATA% and this script keep that name.
; Build: cargo build --release, then
;   iscc installer\ytm-rs.iss
; Output: installer\Output\aeri-setup-<version>.exe
; ARM64: cargo build --release --target aarch64-pc-windows-msvc, then
;   iscc /DArm64 installer\ytm-rs.iss  ->  aeri-setup-<version>-arm64.exe

#define AppName "Aeri"
; A nightly build passes its own: iscc /DAppVersion=0.2.34-nightly.20261110
#ifndef AppVersion
  #define AppVersion "0.5.1"
#endif
#define AppExe "ytm-rs.exe"
#ifdef Arm64
  #define Arch "arm64"
  #define Suffix "-arm64"
  #define BinDir "..\target\aarch64-pc-windows-msvc\release"
#else
  #define Arch "x64compatible"
  #define Suffix ""
  #define BinDir "..\target\release"
#endif

[Setup]
; Not upstream's: with that, winget and upstream's own installer would take this fork for
; theirs and put the official app in its place. src/update.rs has it too.
AppId={{B1F4D0E7-83A5-4E0C-9A6D-2C71E85F3B96}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=aileboeth
AppPublisherURL=https://github.com/aileboeth/aeri
AppSupportURL=https://github.com/aileboeth/aeri
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Not the folder of an install from before the rename: RemoveOldShortcuts empties that one.
UsePreviousGroup=no
; Per-user install by default (no UAC prompt); the user can pick all-users instead.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed={#Arch}
ArchitecturesInstallIn64BitMode={#Arch}
MinVersion=10.0
OutputBaseFilename=aeri-setup-{#AppVersion}{#Suffix}
Compression=lzma2/ultra
SolidCompression=yes
WizardStyle=modern
; Chinese, whatever Windows itself is shown in; /LANG=en for English.
ShowLanguageDialog=no
LanguageDetectionMethod=none
SetupIconFile=..\assets\icon\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
; Asked for by EndRunning instead: Windows' own way asks every window to close, which with
; "Close to tray" on only hides the app, and takes its tray icon.
CloseApplications=no

#ifdef Arm64
[Messages]
; Setup shows this when the processor isn't allowed, and on ARM64 that only happens on an
; Intel or AMD PC, where the default "doesn't support this version of Windows" misleads (#117).
WindowsVersionNotSupported=This is the Aeri installer for Windows on ARM PCs, and this PC has an Intel or AMD processor.%n%nDownload aeri-setup-{#AppVersion}.exe instead, the one without -arm64 in its name.
#endif

[Languages]
Name: "zh"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
en.Running=Aeri is running, perhaps in the notification area.%n%nClose it and go on?
en.Kept=Aeri is still running, so nothing was installed.
en.StillRunning=Aeri couldn't be closed. Close it, then try again.
zh.Running=Aeri 正在运行，也可能是在后台。%n%n要关闭它并继续吗？
zh.Kept=Aeri 还在运行，所以没有安装。
zh.StillRunning=没能关闭 Aeri，请先手动关闭它再重试。
en.DataTitle=Data Folder
en.DataAbout=Where should Aeri keep its data?
en.DataHint=Settings, caches, lyrics and the listening history go in this folder. Updates and uninstalling leave it alone. To go on with the data of a portable copy, choose its "data" folder.
zh.DataTitle=数据存放位置
zh.DataAbout=Aeri 的数据放在哪里？
zh.DataHint=设置、缓存、歌词和听歌记录都放在这个文件夹里，更新和卸载都不会删除它。想接着用便携版的数据，就选便携版里的 data 文件夹。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#BinDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
; Settings › App icon's icons, where every user can read them, for the shortcuts below.
Source: "..\assets\icon\variants\*.ico"; DestDir: "{app}\icons"; Flags: ignoreversion

[Icons]
; With the app icon picked in Settings, so an update doesn't put the classic one back.
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{code:ShortcutIcon}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{code:ShortcutIcon}"; Tasks: desktopicon

[Registry]
; aeri:// links (jam invites, themes), and the ytm-rs:// ones from before the rename.
; HKA is HKCU for per-user installs, HKLM for all-users. The installed app also re-registers itself under HKCU on launch
; (an all-users uninstall removes those in CurUninstallStepChanged).
Root: HKA; Subkey: "Software\Classes\ytm-rs"; ValueType: string; ValueName: ""; ValueData: "URL:ytm-rs Protocol"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\ytm-rs"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\ytm-rs\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"
Root: HKA; Subkey: "Software\Classes\ytm-rs\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\aeri"; ValueType: string; ValueName: ""; ValueData: "URL:aeri Protocol"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\aeri"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\aeri\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"
Root: HKA; Subkey: "Software\Classes\aeri\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""
; Settings › General › Open when you sign in writes this value; it goes with the app.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "ytm-rs"; Flags: uninsdeletevalue dontcreatekey

[UninstallDelete]
; Installers downloaded by the in-app updater.
Type: filesandordirs; Name: "{code:DataDir}\updates"
Type: files; Name: "{app}\data-dir.txt"
; The app's own Start menu shortcut on an all-users install, for a custom app icon, by its
; name now and from before the rename.
Type: files; Name: "{userprograms}\{#AppName}\{#AppName}.lnk"
Type: files; Name: "{userprograms}\{#AppName}\ytm-rs.lnk"
Type: dirifempty; Name: "{userprograms}\{#AppName}"
Type: files; Name: "{userprograms}\ytm-rs\ytm-rs.lnk"
Type: dirifempty; Name: "{userprograms}\ytm-rs"

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  // Settings › App icon's icons but Classic, as named in appicon.rs (a test checks).
  IconVariants = ',official,smilering,gear,wave,vinyl,lyrics,duet,kawarp,fluent,';

var
  DataPage: TInputDirWizardPage;
  // Where the data was before this install, by what the last one was told.
  LastDataDir: String;

function UsualDataDir: String;
begin
  Result := ExpandConstant('{userappdata}\ytm-rs\data');
end;

// Asked after the program's own folder. A silent install (the app's updates) keeps the last
// choice; /DATADIR= sets it.
procedure InitializeWizard;
begin
  LastDataDir := GetPreviousData('DataDir', UsualDataDir);
  DataPage := CreateInputDirPage(wpSelectDir, CustomMessage('DataTitle'), CustomMessage('DataAbout'), CustomMessage('DataHint'), False, '');
  DataPage.Add('');
  DataPage.Values[0] := ExpandConstant('{param:DATADIR|' + LastDataDir + '}');
end;

function DataDir(Param: String): String;
begin
  Result := RemoveBackslashUnlessRoot(Trim(DataPage.Values[0]));
  // Not loose in the root of a drive.
  if Length(AddBackslash(Result)) = 3 then
    Result := AddBackslash(Result) + 'Aeri Data';
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  // As it will be, so it's seen.
  if CurPageID = DataPage.ID then
    DataPage.Values[0] := DataDir('');
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'DataDir', DataDir(''));
end;

// Whether what was in the last place is to be copied to the one picked now.
function CopiesData: Boolean;
begin
  Result := (CompareText(DataDir(''), LastDataDir) <> 0) and FileExists(LastDataDir + '\app.ron') and not FileExists(DataDir('') + '\app.ron');
end;

// Tells the app where its data is (src/update.rs, chosen_data_dir), and copies what was in
// the last place to a new one with none yet. The old copy stays.
procedure SettleDataDir;
var
  Told: String;
  Code: Integer;
begin
  Told := ExpandConstant('{app}\data-dir.txt');
  if CompareText(DataDir(''), UsualDataDir) = 0 then
    DeleteFile(Told)
  else
    SaveStringsToUTF8FileWithoutBOM(Told, [DataDir('')], False);
  if CopiesData then
    Exec(ExpandConstant('{sys}\robocopy.exe'), '"' + LastDataDir + '" "' + DataDir('') + '" /E /R:1 /W:1 /XD "' + LastDataDir + '\updates"', '', SW_HIDE, ewWaitUntilTerminated, Code);
  // Nothing saved yet, installed in Chinese: the app starts in it as well, whatever Windows is
  // shown in, with translations into it and the desktop lyrics on.
  if (ActiveLanguage = 'zh') and not FileExists(DataDir('') + '\app.ron') and ForceDirectories(DataDir('')) then
    SaveStringToFile(DataDir('') + '\app.ron', '{"language":"zh-CN","lyric_lang":"zh-CN","show_trans":"1","desktop_lyrics":"1"}', False);
end;

// The icon for the app's shortcuts: the one picked in Settings › App icon (the app saves its
// name in its data folder) when it's one of IconVariants and in {app}\icons, else the exe's
// own, the classic one. The app points its shortcuts at the same file (appicon.rs).
function ShortcutIcon(Param: String): String;
var
  Saved: AnsiString;
  Dir, Id, Ico: String;
begin
  Result := ExpandConstant('{app}\{#AppExe}');
  // The shortcuts are made before the data is copied.
  Dir := DataDir('');
  if CopiesData then
    Dir := LastDataDir;
  if not LoadStringFromFile(Dir + '\app_icon', Saved) then
    Exit;
  Id := Trim(String(Saved));
  // Only a name from the list: never a path, nor an icon an older version left behind.
  if (Id = '') or (Pos(',', Id) > 0) or (Pos(',' + Id + ',', IconVariants) = 0) then
    Exit;
  Ico := ExpandConstant('{app}\icons\') + Id + '.ico';
  if FileExists(Ico) then
    Result := Ico;
end;

// How many copies of this install's exe run (its helpers are the same exe), ended if `Stop`.
// By its path: a portable copy elsewhere is left alone. 0 where Windows can't say.
function Running(Stop: Boolean): Integer;
var
  Locator, Service, Found, One: Variant;
  I: Integer;
begin
  Result := 0;
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Found := Service.ExecQuery('SELECT * FROM Win32_Process WHERE Name = ''{#AppExe}''');
    for I := 0 to Found.Count - 1 do
    begin
      One := Found.ItemIndex(I);
      if VarIsNull(One.ExecutablePath) or (CompareText(One.ExecutablePath, ExpandConstant('{app}\{#AppExe}')) <> 0) then
        Continue;
      Result := Result + 1;
      if Stop then
        One.Terminate(0);
    end;
  except
    Log('Running: ' + GetExceptionMessage);
  end;
end;

// Whether the exe can't be replaced: it runs with more rights than this installer has, where
// Windows doesn't say whose path a process has.
function InUse: Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(ExpandConstant('{app}\{#AppExe}')) then
    Exit;
  try
    Stream := TFileStream.Create(ExpandConstant('{app}\{#AppExe}'), fmOpenReadWrite);
    Stream.Free;
  except
    Result := True;
  end;
end;

// Asks the running copy to save and leave, over the pipe it takes links from (src/deeplink.rs).
// Versions up to 0.5.1.5 don't know the message. False: nobody there to ask.
function AskToLeave: Boolean;
var
  Stream: TFileStream;
  User, Pipe: String;
  Msg: AnsiString;
  I: Integer;
begin
  Result := False;
  User := GetEnv('USERNAME');
  for I := 1 to Length(User) do
    if Pos(Lowercase(User[I]), 'abcdefghijklmnopqrstuvwxyz0123456789-_') = 0 then
      User[I] := '_';
  // /PIPE= is for tests, whose copies have pipes of their own.
  Pipe := ExpandConstant('{param:PIPE|ytm-rs-jam-' + User + '}');
  Msg := Utf8Encode('quit ' + ExpandConstant('{app}\{#AppExe}') + #10);
  try
    Stream := TFileStream.Create('\\.\pipe\' + Pipe, fmOpenWrite);
    try
      Stream.WriteBuffer(Msg, Length(Msg));
      Result := True;
    finally
      Stream.Free;
    end;
  except
    Log('AskToLeave: ' + GetExceptionMessage);
  end;
end;

const
  Ended = 0;
  Kept = 1;
  Stuck = 2;

// Has the app leave, asking first unless nobody's there to ask. It gets a while to save and go
// by itself; after that it's ended, and what was changed in the last 30 seconds may be lost.
function EndRunning(Silent: Boolean): Integer;
var
  I, Patience: Integer;
begin
  Result := Ended;
  if (Running(False) = 0) and not InUse then
    Exit;
  if not Silent and (MsgBox(CustomMessage('Running'), mbConfirmation, MB_OKCANCEL) <> IDOK) then
  begin
    Result := Kept;
    Exit;
  end;
  Patience := 0;
  if AskToLeave then
    Patience := 30;
  for I := 1 to Patience + 25 do
  begin
    if (Running(I > Patience) = 0) and not InUse then
      Exit;
    Sleep(200);
  end;
  Result := Stuck;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  case EndRunning(WizardSilent) of
    Kept: Result := CustomMessage('Kept');
    Stuck: Result := CustomMessage('StillRunning');
  end;
end;

function InitializeUninstall: Boolean;
var
  How: Integer;
begin
  How := EndRunning(UninstallSilent);
  Result := How = Ended;
  if (How = Stuck) and not UninstallSilent then
    MsgBox(CustomMessage('StillRunning'), mbError, MB_OK);
end;

// Removes the shortcuts an install from before the rename left, each only once the one by
// the new name is there: the desktop one stays if this install made no new one.
procedure RemoveOldShortcuts(Folder: String);
begin
  if FileExists(ExpandConstant('{group}\{#AppName}.lnk')) then
  begin
    DeleteFile(Folder + '\ytm-rs.lnk');
    DeleteFile(Folder + '\Uninstall ytm-rs.lnk');
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  // After [Icons], and once nothing can roll the install back.
  if CurStep <> ssPostInstall then
    Exit;
  SettleDataDir;
  RemoveOldShortcuts(ExpandConstant('{autoprograms}\ytm-rs'));
  RemoveDir(ExpandConstant('{autoprograms}\ytm-rs'));
  // Going back to a version from before the rename puts them in the new folder.
  RemoveOldShortcuts(ExpandConstant('{group}'));
  if FileExists(ExpandConstant('{autodesktop}\{#AppName}.lnk')) then
    DeleteFile(ExpandConstant('{autodesktop}\ytm-rs.lnk'));
end;

// Removes the link scheme the app registered for this user at launch, if it still opens this
// install's exe: a per-user install beside this one has the same key.
procedure RemoveUserScheme(Scheme: String);
var
  Key, Command: String;
begin
  Key := 'Software\Classes\' + Scheme;
  if RegQueryStringValue(HKCU, Key + '\shell\open\command', '', Command)
    and (CompareText(Command, ExpandConstant('"{app}\{#AppExe}" "%1"')) = 0) then
    RegDeleteKeyIncludingSubkeys(HKCU, Key);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  // A per-user install's own keys are those in [Registry], which go with it.
  if (CurUninstallStep <> usPostUninstall) or not IsAdminInstallMode then
    Exit;
  RemoveUserScheme('aeri');
  RemoveUserScheme('ytm-rs');
end;
