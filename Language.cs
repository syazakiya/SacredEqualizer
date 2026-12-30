using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace SacredEqualizer;

// Each row holds the source string followed by EN, ES, DE, FR and PT-BR.
internal static class Lang
{
    public static readonly string[] Codes={"ru","en","es","de","fr","pt-BR"};
    public static readonly string[] Names={"Русский","English","Español","Deutsch","Français","Português (BR)"};
    static readonly Dictionary<string,string[]> rows=Load();
    static volatile int index=1;
    public static string Code {
        get=>Codes[index];
        set { int i=Array.IndexOf(Codes,value); index=i<0?1:i; }
    }
    static Dictionary<string,string[]> Load()
    {
        var result=new Dictionary<string,string[]>(StringComparer.Ordinal);
        foreach(string name in new[]{"UiText.tsv","Messages.tsv"}) {
            using var reader=new StreamReader(typeof(Lang).Assembly.GetManifestResourceStream(name));
            while(reader.ReadLine() is string line) {
                if(string.IsNullOrWhiteSpace(line)) continue;
                var fields=line.Replace(@"\n","\n").Split('\t').Select(s=>s.Trim()).ToArray();
                if(fields.Length!=Codes.Length || fields.Any(string.IsNullOrEmpty)) throw new InvalidDataException(name+": "+line);
                result[fields[0]]=fields;
            }
        }
        return result;
    }
    public static bool Has(string key)=>!string.IsNullOrEmpty(key) && rows.ContainsKey(key.Trim());
    public static string T(string key)
    {
        if(string.IsNullOrEmpty(key) || !rows.TryGetValue(key.Trim(),out var values)) return key;
        return (key.StartsWith(" ")?" ":"")+values[index]+(key.EndsWith(" ")?" ":"");
    }
    public static string F(string key,object value)=>string.Format(T(key),value);
}
