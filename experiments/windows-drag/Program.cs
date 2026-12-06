using System;
using System.IO;
using System.Text;
using System.Drawing;
using System.Windows.Forms;
using System.Collections.Generic;
using System.Security.Cryptography;
using System.Web.Script.Serialization;

public class RefShelfDragProbe : Form {
    readonly string root;
    readonly string[] files;
    readonly byte[] gif;
    readonly TextBox log = new TextBox();
    string source = "external source";
    public RefShelfDragProbe(string directory) {
        root = Path.GetFullPath(directory);
        files = new[] { Path.Combine(root,"sample.gif"), Path.Combine(root,"sample.mp4") };
        gif = File.ReadAllBytes(files[0]);
        Text = "RefShelf P01 - native drag probe"; ClientSize = new Size(900,510);
        StartPosition = FormStartPosition.CenterScreen;
        var physical = new Button { Text="Drag 2 full files (GIF + MP4)", Bounds=new Rectangle(20,25,390,65) };
        physical.MouseDown += delegate {
            source = "physical files";
            var data = new DataObject(); data.SetData(DataFormats.FileDrop,files);
            physical.DoDragDrop(data,DragDropEffects.Copy);
        };
        var virtualFile = new Button { Text="Drag virtual GIF stream", Bounds=new Rectangle(20,105,390,65) };
        virtualFile.MouseDown += delegate {
            source = "virtual GIF stream";
            byte[] descriptor = new byte[596];
            Array.Copy(BitConverter.GetBytes(1),0,descriptor,0,4);
            Array.Copy(BitConverter.GetBytes(0x44),0,descriptor,4,4);
            Array.Copy(BitConverter.GetBytes(0x80),0,descriptor,40,4);
            Array.Copy(BitConverter.GetBytes(gif.Length),0,descriptor,72,4);
            byte[] name = Encoding.Unicode.GetBytes("virtual-probe.gif\0");
            Array.Copy(name,0,descriptor,76,name.Length);
            var data = new DataObject();
            data.SetData("FileGroupDescriptorW",new MemoryStream(descriptor));
            data.SetData("FileContents",new MemoryStream(gif));
            virtualFile.DoDragDrop(data,DragDropEffects.Copy);
        };
        var target = new Label { Text="DROP HERE\r\nActual OLE IDataObject receiver", Bounds=new Rectangle(440,25,435,145), BorderStyle=BorderStyle.FixedSingle, TextAlign=ContentAlignment.MiddleCenter, AllowDrop=true };
        target.DragEnter += delegate(object sender, DragEventArgs e) { e.Effect=DragDropEffects.Copy; };
        target.DragDrop += delegate(object sender, DragEventArgs e) {
            var details = new Dictionary<string,object>();
            string status="unsupported", limitation="No supported file payload";
            try {
                details["formats"]=e.Data.GetFormats(false);
                if (e.Data.GetDataPresent(DataFormats.FileDrop)) {
                    var paths=(string[])e.Data.GetData(DataFormats.FileDrop);
                    var received=new List<object>();
                    foreach (var path in paths) {
                        if (!Path.GetFullPath(path).StartsWith(root+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)) throw new Exception("Only disposable sandbox files may be read");
                        byte[] bytes=File.ReadAllBytes(path);
                        received.Add(new { file=Path.GetFileName(path), length=bytes.Length, sha256=Hash(bytes) });
                    }
                    details["files"]=received; status="passed"; limitation=null;
                } else if (e.Data.GetDataPresent("FileContents")) {
                    using (var stream=e.Data.GetData("FileContents") as Stream) {
                        if (stream==null) throw new Exception("FileContents is not a Stream; indexed COM adapter required");
                        using (var memory=new MemoryStream()) {
                            stream.CopyTo(memory); byte[] bytes=memory.ToArray();
                            details["length"]=bytes.Length; details["sha256"]=Hash(bytes);
                            if (Hash(bytes)!=Hash(gif)) throw new Exception("Virtual bytes differ from complete reference GIF");
                        }
                    }
                    status="passed"; limitation=null;
                }
            } catch (Exception error) { status="failed"; limitation=error.Message; }
            var record=new Dictionary<string,object> { {"capability","native-drag"},{"source",source},{"target","Windows Forms OLE receiver"},{"media_type","gif/mp4"},{"status",status},{"limitation",limitation},{"detail",details} };
            string json=new JavaScriptSerializer().Serialize(record);
            File.AppendAllText(Path.Combine(root,"drag-results.jsonl"),json+Environment.NewLine,new UTF8Encoding(false));
            log.AppendText(json+Environment.NewLine+Environment.NewLine); source="external source";
        };
        log.Bounds=new Rectangle(20,195,855,290); log.Multiline=true; log.ReadOnly=true; log.ScrollBars=ScrollBars.Vertical;
        Controls.AddRange(new Control[]{physical,virtualFile,target,log});
    }
    static string Hash(byte[] bytes) { using (var hash=SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(bytes)).Replace("-","").ToLowerInvariant(); }
}
public static class ProbeLauncher {
    [System.STAThread] public static void Main(string[] args) {
        var root=args.Length==1?System.IO.Path.GetFullPath(args[0]):System.AppDomain.CurrentDomain.BaseDirectory.TrimEnd(System.IO.Path.DirectorySeparatorChar);
        if(System.IO.File.ReadAllText(System.IO.Path.Combine(root,".refshelf-p01-sandbox"))!="RefShelf P01 disposable fixtures\n") return;
        System.Windows.Forms.Application.EnableVisualStyles();
        System.Windows.Forms.Application.Run(new RefShelfDragProbe(root));
    }
}
