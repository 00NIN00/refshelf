// Apply the SDK-compiled numeric icon and VERSIONINFO resources to an unsigned staging copy.
// The caller selects the staged path, verifies its original digest and checks version fields.
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Collections.Generic;

public static class RefShelfAppResources {
    [DllImport("kernel32", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr BeginUpdateResourceW(string file, bool deleteExisting);
    [DllImport("kernel32", SetLastError=true)]
    static extern bool UpdateResourceW(IntPtr update, IntPtr type, IntPtr name, ushort lang, byte[] bytes, uint length);
    [DllImport("kernel32", SetLastError=true)]
    static extern bool EndUpdateResourceW(IntPtr update, bool discard);
    [DllImport("kernel32", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr LoadLibraryExW(string file, IntPtr h, uint flags);
    [DllImport("kernel32", SetLastError=true)]
    static extern IntPtr FindResourceExW(IntPtr h, IntPtr type, IntPtr name, ushort lang);
    [DllImport("kernel32", SetLastError=true)] static extern uint SizeofResource(IntPtr h,IntPtr r);
    [DllImport("kernel32", SetLastError=true)] static extern IntPtr LoadResource(IntPtr h, IntPtr r);
    [DllImport("kernel32")] static extern IntPtr LockResource(IntPtr h);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr h);

    sealed class Entry { public ushort Type, Id; public byte[] Bytes; }
    const ushort EnglishUS=1033;
    static List<Entry> Read(string res) {
        var items=new List<Entry>();
        using(var reader=new BinaryReader(File.OpenRead(res))) {
            var f=reader.BaseStream;
            while(f.Position<f.Length){
                long start=f.Position; uint size=reader.ReadUInt32(), header=reader.ReadUInt32();
                if(header!=32 || start+header+size>f.Length || size>1024*1024)throw new InvalidDataException("Unexpected RC resource layout");
                if(reader.ReadUInt16()!=65535)throw new InvalidDataException("Expected numeric resource type");
                ushort type=reader.ReadUInt16();
                if(reader.ReadUInt16()!=65535)throw new InvalidDataException("Expected numeric resource id");
                ushort id=reader.ReadUInt16();reader.ReadUInt32();reader.ReadUInt16();ushort lang=reader.ReadUInt16();
                f.Position=start+header;
                if(size>0){
                    if(lang!=EnglishUS || !(type==3 || (id==1 && (type==14 || type==16))))throw new InvalidDataException("Unexpected RC resource");
                    items.Add(new Entry{Type=type,Id=id,Bytes=reader.ReadBytes((int)size)});
                }
                f.Position=(start+header+size+3)&~3L;
            }
        }
        if(items.FindAll(x=>x.Type==14).Count!=1 || items.FindAll(x=>x.Type==16).Count!=1 || items.FindAll(x=>x.Type==3).Count!=7)
            throw new InvalidDataException("Missing expected icon sizes or version resource");
        return items;
    }
    public static void Apply(string file,string res) {
        var items=Read(res);
        IntPtr h=BeginUpdateResourceW(file,false); if(h==IntPtr.Zero)throw new Win32Exception();
        bool updated=false;
        try {
            foreach(var e in items)if(!UpdateResourceW(h,(IntPtr)e.Type,(IntPtr)e.Id,EnglishUS,e.Bytes,(uint)e.Bytes.Length))throw new Win32Exception();
            updated=true;
        } finally {if(!EndUpdateResourceW(h,!updated))throw new Win32Exception();}
        // Load as data, not executable code. Every resource must survive byte-for-byte.
        h=LoadLibraryExW(file,IntPtr.Zero,2);if(h==IntPtr.Zero)throw new Win32Exception();
        try {foreach(var e in items){
            var r=FindResourceExW(h,(IntPtr)e.Type,(IntPtr)e.Id,EnglishUS);
            if(r==IntPtr.Zero || SizeofResource(h,r)!=e.Bytes.Length)throw new InvalidDataException("Missing staged app resource");
            var ptr=LockResource(LoadResource(h,r)); if(ptr==IntPtr.Zero)throw new Win32Exception();
            var bytes=new byte[e.Bytes.Length];Marshal.Copy(ptr,bytes,0,bytes.Length);
            for(int i=0;i<bytes.Length;i++)if(bytes[i]!=e.Bytes[i])throw new InvalidDataException("Staged app resource differs");
        }} finally {FreeLibrary(h);}
    }
}
