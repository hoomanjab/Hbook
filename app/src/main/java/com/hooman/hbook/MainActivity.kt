package com.hooman.hbook

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.widget.*
import java.io.File

private data class PaperTheme(val name:String, val bg:String, val fg:String, val muted:String, val accent:String)

class MainActivity : Activity() {
    private val store by lazy { ReaderStore(this) }
    private var book: EpubBook? = null
    private var chapterIndex = 0
    private var bookKey = ""
    private lateinit var root: LinearLayout
    private lateinit var web: WebView
    private lateinit var chapterLabel: TextView
    private var themeIndex = 0
    private var fontSize = 19
    private var lineHeight = 1.85
    private val themes = listOf(
        PaperTheme("Ivory", "#F6F1E5", "#302D28", "#8B8172", "#9B6A48"),
        PaperTheme("White", "#FFFFFF", "#252525", "#777777", "#536B78"),
        PaperTheme("Night", "#191B1D", "#E4E0D8", "#A5A29A", "#C49A6C"),
        PaperTheme("Moss", "#E8EBDD", "#30382D", "#77806D", "#647A54"),
        PaperTheme("Rose", "#F2E5E4", "#392F31", "#8B7476", "#A15F68"),
        PaperTheme("Petrol", "#E2ECEB", "#263A3A", "#718684", "#477B78")
    )
    override fun onCreate(savedInstanceState: Bundle?) { super.onCreate(savedInstanceState); buildHome() }
    private fun baseLayout() {
        root = LinearLayout(this).apply { orientation=LinearLayout.VERTICAL; setBackgroundColor(Color.parseColor(themes[themeIndex].bg)) }
        setContentView(root)
        window.statusBarColor=Color.parseColor(themes[themeIndex].bg); window.navigationBarColor=window.statusBarColor
        window.decorView.systemUiVisibility=View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
    }
    private fun label(text:String,size:Float,color:Int=Color.DKGRAY)=TextView(this).apply { this.text=text; textSize=size; setTextColor(color) }
    private fun buildHome() {
        baseLayout()
        val pad=24
        root.addView(label("Hbook",30f,Color.rgb(48,45,40)).apply { setPadding(pad,40,pad,4) })
        root.addView(label("A quiet place for reading.",14f,Color.GRAY).apply { setPadding(pad,0,pad,30) })
        val open=Button(this).apply { text="Open an EPUB"; isAllCaps=false; setOnClickListener { pickBook() } }
        root.addView(open,LinearLayout.LayoutParams(-1,-2).apply { setMargins(pad,0,pad,12) })
        val hint=label("Your books stay on this device.\nNotes and reading position are saved locally.",13f,Color.GRAY)
        hint.setPadding(14,24,14,0); root.addView(hint)
    }
    private fun pickBook() { startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).apply { addCategory(Intent.CATEGORY_OPENABLE); type="application/epub+zip"; addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION) },41) }
    @Deprecated("Compatibility") override fun onActivityResult(requestCode:Int,resultCode:Int,data:Intent?) { super.onActivityResult(requestCode,resultCode,data); if(requestCode!=41||resultCode!=RESULT_OK){return}; val uri=data?.data?:return; try{contentResolver.takePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION)}catch(_:Exception){}; Thread { try { val parsed=EpubBook.open(this,uri); runOnUiThread { book=parsed; bookKey="${parsed.title}:${parsed.author}"; chapterIndex=store.chapter(bookKey).coerceIn(0,parsed.chapters.lastIndex); buildReader() } } catch(e:Exception){runOnUiThread{AlertDialog.Builder(this).setTitle("Could not open book").setMessage(e.message?:"Invalid EPUB").setPositiveButton("OK",null).show()}} }.start() }
    private fun buildReader() {
        val b=book?:return; baseLayout()
        val top=LinearLayout(this).apply { gravity=Gravity.CENTER_VERTICAL; orientation=LinearLayout.HORIZONTAL; setPadding(8,6,8,6) }
        top.addView(Button(this).apply { text="‹"; isAllCaps=false; setOnClickListener { buildHome() } })
        val title=label(b.title,16f,Color.parseColor(themes[themeIndex].fg)); top.addView(title,LinearLayout.LayoutParams(0,-2,1f).apply{leftMargin=8})
        top.addView(Button(this).apply { text="⋯"; isAllCaps=false; setOnClickListener { showMenu() } })
        root.addView(top)
        chapterLabel=label("",12f,Color.parseColor(themes[themeIndex].muted)).apply { setPadding(20,4,20,6) }; root.addView(chapterLabel)
        web=WebView(this).apply {
            setBackgroundColor(Color.parseColor(themes[themeIndex].bg)); settings.javaScriptEnabled=true; settings.domStorageEnabled=false; settings.allowFileAccess=true; settings.allowContentAccess=true
            webChromeClient=WebChromeClient(); addJavascriptInterface(SelectionBridge(),"Hbook")
            setOnScrollChangeListener { _,_,y,_,_ -> store.saveProgress(bookKey,chapterIndex,y) }
        }
        root.addView(web,LinearLayout.LayoutParams(-1,0,1f))
        val bottom=LinearLayout(this).apply { gravity=Gravity.CENTER; orientation=LinearLayout.HORIZONTAL; setPadding(6,5,6,8) }
        bottom.addView(Button(this).apply{text="‹";isAllCaps=false;setOnClickListener{moveChapter(-1)}})
        bottom.addView(Button(this).apply{text="Contents";isAllCaps=false;setOnClickListener{showContents()}})
        bottom.addView(Button(this).apply{text="Theme";isAllCaps=false;setOnClickListener{showThemes()}})
        bottom.addView(Button(this).apply{text="Note";isAllCaps=false;setOnClickListener{addNoteDialog()}})
        bottom.addView(Button(this).apply{text="Quote";isAllCaps=false;setOnClickListener{quoteSelection()}})
        bottom.addView(Button(this).apply{text="›";isAllCaps=false;setOnClickListener{moveChapter(1)}})
        root.addView(bottom)
        loadChapter(store.scroll(bookKey))
    }
    private fun loadChapter(scroll:Int=0) {
        val b=book?:return; val c=b.chapters[chapterIndex]; chapterLabel.text="${chapterIndex+1} / ${b.chapters.size}   ·   ${c.title}"
        val t=themes[themeIndex]
        val css="<style>html,body{background:${t.bg}!important;color:${t.fg}!important;font-family:serif;font-size:${fontSize}px;line-height:$lineHeight;margin:0;padding:18px 22px 38px;text-align:start;direction:auto}img{max-width:100%;height:auto}p{margin:0 0 1em}a{color:${t.accent}}*{max-width:100%;box-sizing:border-box}::selection{background:#d9b66b;color:#241e17}</style>"
        val bridgeScript="<script>(function(){document.addEventListener('selectionchange',function(){var s=window.getSelection();if(s&&s.toString().trim().length){Hbook.selected(s.toString())}})})();</script>"
        val html=if(c.html.contains("</head>",true)) c.html.replaceFirst(Regex("</head>",RegexOption.IGNORE_CASE),"$css</head>").replace(Regex("</body>",RegexOption.IGNORE_CASE),"$bridgeScript</body>") else "<html><head><meta charset='utf-8'>$css</head><body>${c.html}$bridgeScript</body></html>"
        web.loadDataWithBaseURL(c.baseUrl,html,"text/html","UTF-8",null)
        if(scroll>0) web.postDelayed({web.scrollTo(0,scroll)},250)
    }
    private fun moveChapter(delta:Int){ val b=book?:return; chapterIndex=(chapterIndex+delta).coerceIn(0,b.chapters.lastIndex); store.saveProgress(bookKey,chapterIndex,0); loadChapter() }
    private fun showContents(){ val b=book?:return; AlertDialog.Builder(this).setTitle("Contents").setItems(b.chapters.mapIndexed{i,c->"${i+1}. ${c.title}"}.toTypedArray()){_,which->chapterIndex=which;store.saveProgress(bookKey,which,0);loadChapter()}.show() }
    private fun showThemes(){ AlertDialog.Builder(this).setTitle("Paper") .setItems(themes.map{it.name}.toTypedArray()){_,i->themeIndex=i;buildReader()}.show() }
    private fun showMenu(){ val options=arrayOf("Contents","Paper theme","Text size","Line spacing","Saved notes & highlights","Create quote card")
        AlertDialog.Builder(this).setItems(options){_,i->when(i){0->showContents();1->showThemes();2->adjustSize();3->adjustLineSpacing();4->showMarks();5->quoteSelection()}}.show() }
    private fun adjustSize(){ val seek=SeekBar(this).apply{max=18;progress=fontSize-14}; AlertDialog.Builder(this).setTitle("Text size").setView(seek).setPositiveButton("Apply"){_,_->fontSize=seek.progress+14;loadChapter()}.setNegativeButton("Cancel",null).show() }
    private fun adjustLineSpacing(){ val seek=SeekBar(this).apply{max=12;progress=((lineHeight-1.2)*10).toInt().coerceIn(0,12)}; AlertDialog.Builder(this).setTitle("Line spacing").setView(seek).setPositiveButton("Apply"){_,_->lineHeight=1.2+seek.progress/10.0;loadChapter()}.setNegativeButton("Cancel",null).show() }
    private inner class SelectionBridge { @JavascriptInterface fun selected(text:String){runOnUiThread{selection=text.trim();if(selection.isNotBlank())showSelectionActions()}} }
    @Volatile private var selection=""
    private fun showSelectionActions(){ AlertDialog.Builder(this).setItems(arrayOf("Note","Highlight","Copy","Quote")){_,i->when(i){0->addNoteDialog();1->{store.saveMark(bookKey,"Highlight",selection);Toast.makeText(this,"Highlighted",Toast.LENGTH_SHORT).show()};2->{(getSystemService(CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Book selection",selection))};3->quoteSelection()}}.show() }
    private fun addNoteDialog(){ val input=EditText(this).apply{hint="Write a note"}; AlertDialog.Builder(this).setTitle("Note").setMessage(selection.takeIf{it.isNotBlank()}?:"Add a note to this book").setView(input).setPositiveButton("Save"){_,_->store.saveMark(bookKey,"Note",selection,input.text.toString());selection=""}.setNegativeButton("Cancel",null).show() }
    private fun showMarks(){ val marks=store.marks(bookKey); AlertDialog.Builder(this).setTitle("Notes & highlights").setMessage(marks.joinToString("\n\n"){it.replace('\t','\n')}.ifBlank{"No saved notes yet."}).setPositiveButton("Close",null).show() }
    private fun quoteSelection(){ val text=selection.ifBlank{"Choose a passage in the book, then tap Quote."}; if(selection.isBlank()){Toast.makeText(this,text,Toast.LENGTH_LONG).show();return}; val bmp=Bitmap.createBitmap(1080,1080,Bitmap.Config.ARGB_8888); val c=Canvas(bmp); val t=themes[themeIndex]; c.drawColor(Color.parseColor(t.bg)); val p=Paint(Paint.ANTI_ALIAS_FLAG).apply{color=Color.parseColor(t.fg);textSize=48f;typeface=Typeface.create("serif",Typeface.NORMAL)}; val maxWidth=850f; val words=text.split(Regex("\\s+")); val lines=mutableListOf<String>(); var line=""; for(w in words){val test=if(line.isEmpty())w else "$line $w";if(p.measureText(test)>maxWidth&&line.isNotEmpty()){lines+=line;line=w}else line=test};if(line.isNotEmpty())lines+=line; var y=(1080-lines.size*66)/2f;lines.forEach{c.drawText(it.take(45),115f,y,p);y+=66}; val file=File(cacheDir,"quote-${System.currentTimeMillis()}.png");file.outputStream().use{bmp.compress(Bitmap.CompressFormat.PNG,100,it)}; val uri=androidx.core.content.FileProvider.getUriForFile(this,"$packageName.files",file); val intent=Intent(Intent.ACTION_SEND).apply{type="image/png";putExtra(Intent.EXTRA_STREAM,uri);addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)};startActivity(Intent.createChooser(intent,"Share quote card"));store.saveMark(bookKey,"Quote",selection);selection="" }
}
