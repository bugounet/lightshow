<#
.SYNOPSIS
  Compare WASAPI output and rekordbox session levels during playback.
.EXAMPLE
  .\scripts\Measure-DjMaster.ps1 -Seconds 15
  Start playback, then lower the master fader. Compare the audible track,
  the session level and the return to zero on the matching device.
#>
[CmdletBinding()]
param([ValidateRange(1,120)][int]$Seconds=10)
$ErrorActionPreference='Stop'
if (-not ('Lightshow.AudioRoute' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
namespace Lightshow {
[ComImport,Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MmEnumerator {}
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("A95664D2-9614-4F35-A746-DE8DB63617E6")] interface IEnum {
    void EnumAudioEndpoints(int flow,uint states,out IDevices list);
}
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E")] interface IDevices {
    void GetCount(out uint count); void Item(uint index,out IDevice device);
}
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("D666063F-1587-4E43-81F1-B948E807363F")] interface IDevice {
    void Activate(ref Guid iid,int cls,IntPtr args,[MarshalAs(UnmanagedType.IUnknown)]out object obj);
    void OpenPropertyStore(int mode,out IProps props);
    void GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
}
[StructLayout(LayoutKind.Sequential)] struct Key { public Guid fmt; public uint pid; }
[StructLayout(LayoutKind.Explicit,Size=24)] struct Value {
    [FieldOffset(0)] public ushort type; [FieldOffset(8)] public IntPtr ptr;
}
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")] interface IProps {
    void Count(out uint n);void GetAt(uint index,out Key key);
    [PreserveSig] int GetValue(ref Key key,out Value v);
}
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064")] interface IMeter { void GetPeakValue(out float peak); }
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F")] interface ISessions {
    void SessionControl();void Volume();void GetSessionEnumerator(out ISessionEnum list);
}
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8")] interface ISessionEnum {
    void GetCount(out int n); void GetSession(int i,[MarshalAs(UnmanagedType.IUnknown)]out object session);
}
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown),Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D")] interface ISession2 {
    void State(out int state); void GetName();void SetName();void GetIcon();void SetIcon();void GetGroup();void SetGroup();
    void Register();void Unregister();void GetIdentifier();void GetInstance();void GetProcessId(out uint pid);
}
public class AudioRoute {
    [DllImport("ole32.dll")] static extern int PropVariantClear(ref Value v);
    public string Output {get;set;}
    public string Session {get;set;}
    public float Peak {get;set;}
    private IMeter meter;
    private static string Name(IDevice device) {
        IProps props;device.OpenPropertyStore(0,out props);
        var key=new Key {fmt=new Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"),pid=14};
        Value v;int result=props.GetValue(ref key,out v);
        try {
            if (result >= 0 && v.type == (ushort)VarEnum.VT_LPWSTR && v.ptr != IntPtr.Zero)
                return Marshal.PtrToStringUni(v.ptr);
            string id;device.GetId(out id);
            return id;
        } finally {PropVariantClear(ref v);}
    }
    public static AudioRoute[] Measure(int seconds) {
        var list=new List<AudioRoute>();
        var en=(IEnum)new MmEnumerator();
        IDevices devs;en.EnumAudioEndpoints(0,1,out devs);
        uint count;devs.GetCount(out count);
        var meterId=typeof(IMeter).GUID;var sessionsId=typeof(ISessions).GUID;
        for(uint i=0;i<count;i++) {
            IDevice d;devs.Item(i,out d);var name=Name(d);
            object m;
            try {
                d.Activate(ref meterId,23,IntPtr.Zero,out m);
                list.Add(new AudioRoute {Output=name,Session="Windows mix",meter=(IMeter)m});
            } catch(Exception ex) {
                list.Add(new AudioRoute {Output=name,Session="Windows mix (HRESULT "+ex.HResult.ToString("X8")+")",Peak=float.NaN});
            }
            object manager;
            try {d.Activate(ref sessionsId,23,IntPtr.Zero,out manager);}
            catch(Exception ex) {
                list.Add(new AudioRoute {Output=name,Session="Sessions (HRESULT "+ex.HResult.ToString("X8")+")",Peak=float.NaN});
                continue;
            }
            ISessionEnum sessions;((ISessions)manager).GetSessionEnumerator(out sessions);
            int n;sessions.GetCount(out n);
            for(int j=0;j<n;j++) {
                object s;sessions.GetSession(j,out s);uint pid;((ISession2)s).GetProcessId(out pid);
                if (pid==0) continue;
                string process;
                try {using(var p=Process.GetProcessById((int)pid)) {process=p.ProcessName;}}
                catch (ArgumentException) {continue;}
                if(process.IndexOf("rekordbox", StringComparison.OrdinalIgnoreCase)<0) continue;
                var sm=s as IMeter;
                if(sm!=null) list.Add(new AudioRoute{Output=name,Session=process,meter=sm});
            }
        }
        var clock=Stopwatch.StartNew();
        do {
            foreach(var endpoint in list) {
                if(endpoint.meter==null) continue;
                float level;endpoint.meter.GetPeakValue(out level);endpoint.Peak=Math.Max(endpoint.Peak,level);
            }
            Thread.Sleep(40);
        } while(clock.Elapsed.TotalSeconds<seconds);
        return list.ToArray();
    }
}
}
'@
}
[Lightshow.AudioRoute]::Measure($Seconds) | Select-Object Output,Session,@{Name='Peak_dBFS';Expression={
    if ([float]::IsNaN($_.Peak)) { 'unavailable' }
    elseif ($_.Peak -gt 0) { [Math]::Round(20*[Math]::Log10($_.Peak),1) } else { '-inf' }
}}
