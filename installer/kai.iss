; 界のインストーラー (ADR 0018、CONTRACTS §14)。`cargo xtask installer` が、版と実行ファイルの場所を渡して作る。
; 作品の置き場は空のフォルダを作るだけで、中には触れない (INV-016)。動いているものを強制終了しない (INV-012)。

#ifndef AppVersion
  #error cargo xtask installer で作ってください
#endif
; この番号は変えない。変えると、更新ではなく別のアプリとして入る
#define Id "FA828584-01F9-440B-A983-707AD44D1B43"
#define Name "界 - Kai -"

[Setup]
AppId={{{#Id}}
AppName={#Name}
AppVersion={#AppVersion}
AppVerName={#Name} {#AppVersion}
AppPublisher=Kai
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Kai
DisableDirPage=yes
UsePreviousAppDir=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\kai.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; 閉じさせるかどうかは、下の [Code] で人に聞く
CloseApplications=no
RestartApplications=no

[Languages]
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"

[Dirs]
Name: "{localappdata}\Kai\Works"; Flags: uninsneveruninstall

[Files]
Source: "{#Bin}\kai.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bin}\kai-cli.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#Name}"; Filename: "{app}\kai.exe"
Name: "{userdesktop}\{#Name}"; Filename: "{app}\kai.exe"

[Run]
Filename: "{app}\kai.exe"; Description: "界を開く"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\*.kai-old"

[Code]
const
  OldKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#Id}}_is1';

var
  SetAside: String;

{ 動いている実行ファイルは、書き込みでは開けない }
function InUse(const Path: String): Boolean;
var
  F: TFileStream;
begin
  Result := False;
  if not FileExists(Path) then
    Exit;
  try
    F := TFileStream.Create(Path, fmOpenReadWrite or fmShareExclusive);
    F.Free;
  except
    Result := True;
  end;
end;

{ 閉じてもらうまで待つ。やめたら False }
function WaitClosed(const Path, Ask: String): Boolean;
begin
  Result := True;
  while InUse(Path) do
    if SuppressibleMsgBox(Ask, mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
    begin
      Result := False;
      Exit;
    end;
end;

function InitializeSetup(): Boolean;
var
  Text: String;
  Old, New: Int64;
begin
  Result := True;
  if RegQueryStringValue(HKCU, OldKey, 'DisplayVersion', Text) and StrToVersion(Text, Old) and StrToVersion('{#AppVersion}', New) then
    if ComparePackedVersion(New, Old) < 0 then
    begin
      SuppressibleMsgBox('新しい界 (' + Text + ') が入っています。' + #13#10 +
        '古い版 ({#AppVersion}) では、新しい形式の作品を開けないことがあるため、上書きしません。' + #13#10#13#10 +
        'どうしても戻すときは、先に今の界をアンインストールしてください。作品は残ります。', mbError, MB_OK, IDOK);
      Result := False;
    end;
end;

{ 前の更新で避けた古いもの。まだ使われていれば消えずに残り、次の更新で消す }
procedure DeleteOld();
var
  F: TFindRec;
begin
  if FindFirst(ExpandConstant('{app}\*.kai-old'), F) then
  try
    repeat
      DeleteFile(ExpandConstant('{app}\') + F.Name);
    until not FindNext(F);
  finally
    FindClose(F);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Cli: String;
begin
  Result := '';
  if not WaitClosed(ExpandConstant('{app}\kai.exe'), '界が開いています。閉じてから「再試行」を押してください。') then
  begin
    Result := '界が開いているため、更新しませんでした。';
    Exit;
  end;
  DeleteOld();
  { AI アプリが使っている kai-cli.exe は上書きできないが、名前は変えられる。AI アプリを開き直すまで、古いものが動き続ける }
  Cli := ExpandConstant('{app}\kai-cli.exe');
  if InUse(Cli) then
  begin
    SetAside := ExpandConstant('{app}\kai-cli.') + GetDateTimeString('yyyymmddhhnnss', #0, #0) + '.kai-old';
    if not RenameFile(Cli, SetAside) then
    begin
      SetAside := '';
      Result := 'kai-cli.exe を入れ替えられませんでした。界を使う AI アプリを閉じて、やり直してください。';
    end;
  end;
end;

procedure DeinitializeSetup();
begin
  { 新しいものを置く前に止まったら、名前を戻す }
  if (SetAside <> '') and not FileExists(ExpandConstant('{app}\kai-cli.exe')) then
    RenameFile(SetAside, ExpandConstant('{app}\kai-cli.exe'));
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpFinished) and (SetAside <> '') then
    WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10 +
      '界を使う AI アプリが開いています。開き直すまで、そのアプリの中では前の版が動きます。';
end;

function InitializeUninstall(): Boolean;
var
  F: TFindRec;
  Dir, Ask: String;
begin
  Dir := ExtractFilePath(ExpandConstant('{uninstallexe}'));
  Ask := '界を使う AI アプリが開いています。閉じてから「再試行」を押してください。';
  Result := WaitClosed(Dir + 'kai.exe', '界が開いています。閉じてから「再試行」を押してください。') and WaitClosed(Dir + 'kai-cli.exe', Ask);
  if Result and FindFirst(Dir + '*.kai-old', F) then
  try
    repeat
      Result := WaitClosed(Dir + F.Name, Ask);
    until not Result or not FindNext(F);
  finally
    FindClose(F);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    SuppressibleMsgBox('作品は消していません。次の場所に残っています。' + #13#10 + ExpandConstant('{localappdata}\Kai\Works') + #13#10#13#10 +
      'スマホへの受け渡しの設定も、Windows の資格情報に残っています。', mbInformation, MB_OK, IDOK);
end;
