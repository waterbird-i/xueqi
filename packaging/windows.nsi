Unicode true
RequestExecutionLevel user
SetCompressor /SOLID zlib
ManifestDPIAware true
BrandingText "雪栖 Rust · 0.3.3"
Name "雪栖 Rust"
Icon "${ROOT}/assets/XueqiRust.ico"
OutFile "${OUTPUT}"
VIProductVersion "0.3.3.0"
VIAddVersionKey "ProductName" "雪栖 Rust"
VIAddVersionKey "FileVersion" "0.3.3"
VIAddVersionKey "FileDescription" "雪栖 Rust · 透明桌面雪景"
VIAddVersionKey "LegalCopyright" "Frostline © Yorben Vander Sleyen"
!include "x64.nsh"
!include "LogicLib.nsh"

!ifdef BUILD_REMOVER
  ; 单独先生成完整卸载器，下一步把其 SHA-256 编入管理器。此中间引导包不分发或执行。
  UninstallIcon "${ROOT}/assets/XueqiRust.ico"
  UninstPage uninstConfirm
  UninstPage instfiles
  !uninstfinalize '/bin/cp "%1" "${REMOVER}"' = 0
  Section
    Abort
    WriteUninstaller "$PLUGINSDIR\Uninstall.exe"
  SectionEnd
  Section "Uninstall"
    SetShellVarContext current
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    SetOverwrite off
    ClearErrors
    File "/oname=retire.exe" "${RETIRE}"
    IfErrors preserve
    ExecWait '"$PLUGINSDIR\retire.exe" --confirmed-uninstall' $0
    IfErrors preserve
    IntCmp $0 0 done preserve preserve
    preserve:
    MessageBox MB_ICONSTOP "无法核实当前用户的安装或回收未完成。请先退出雪栖 Rust，检查原安装文件和开始菜单快捷方式后重试。配置和图标备份会保留。" /SD IDOK
    SetErrorLevel 1
    Abort
    done:
  SectionEnd
!else
  !ifdef PORTABLE
    SilentInstall silent
  !else
    Page instfiles
    AutoCloseWindow true
  !endif
  Function .onInit
    SetShellVarContext current
    ${IfNot} ${RunningX64}
      MessageBox MB_ICONSTOP "需要 Windows x64 系统。" /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  FunctionEnd
  Section "雪栖 Rust"
    ; 解包只用当前 NSIS 私有目录。目标路径、独占创建、身份验证和回滚统一交给 Rust。
    InitPluginsDir
    SetOverwrite off
    ClearErrors
    SetOutPath "$PLUGINSDIR\package"
    File "${PAYLOAD}/XueqiRust.exe"
    File "${PAYLOAD}/WebView2Loader.dll"
    File "${PAYLOAD}/LICENSE"
    File "${PAYLOAD}/NOTICE.md"
    File "${PAYLOAD}/ThirdParty.txt"
    File "${PAYLOAD}/WebView2-LICENSE.txt"
    IfErrors extraction_failed
    !ifdef PORTABLE
      System::Call 'kernel32::SetEnvironmentVariableW(w "XQ_PORTABLE_LAUNCHER", w "$EXEPATH") i.r0'
      IntCmp $0 0 extraction_failed
      ExecWait '"$PLUGINSDIR\package\XueqiRust.exe"' $0
      IfErrors launch_failed
      SetErrorLevel $0
      Goto finished
    !else
      File "/oname=Uninstall.exe" "${REMOVER}"
      SetOutPath "$PLUGINSDIR"
      File "/oname=setup-manager.exe" "${INSTALLER}"
      IfErrors extraction_failed
      ${If} ${Silent}
        ExecWait '"$PLUGINSDIR\setup-manager.exe" --silent-install' $0
      ${Else}
        ExecWait '"$PLUGINSDIR\setup-manager.exe" --install' $0
      ${EndIf}
      IfErrors extraction_failed
      IntCmp $0 0 finished
      IntCmp $0 2 launch_failed
      MessageBox MB_ICONSTOP "无法核实本版安装目录、文件、开始菜单快捷方式或注册信息。请退出雪栖 Rust 后检查原件。未知文件和其他版本不会被覆盖。" /SD IDOK
      SetErrorLevel 1
      Abort
    !endif
    extraction_failed:
    MessageBox MB_ICONSTOP "试包解压失败，未能完成安装或启动。" /SD IDOK
    SetErrorLevel 1
    Abort
    launch_failed:
    MessageBox MB_ICONSTOP "启动失败，请核对雪栖 Rust 文件和 Microsoft Edge WebView2 运行时。" /SD IDOK
    SetErrorLevel 2
    finished:
  SectionEnd
!endif
