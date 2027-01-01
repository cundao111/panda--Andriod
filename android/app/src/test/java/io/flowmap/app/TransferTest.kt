package io.flowmap.app

import org.json.JSONObject
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test

class TransferTest {
    private fun bundle(vararg packages:String):JSONObject{
        val groups=JSONArray()
        for(pkg in packages){
            val modes=JSONArray()
            for(name in listOf("默认","重装")){
                val profile=JSONObject().put("package",pkg).put("bindings",JSONArray())
                modes.put(JSONObject().put("name",name).put("profile",profile))
            }
            groups.put(JSONObject().put("package",pkg).put("active",1).put("layouts",modes))
        }
        return JSONObject().put("format","flowmap.collection.1").put("packages",groups)
    }
    @Test fun backupRoundTripAndPackageSelection(){
        val bytes=bundle("org.one","org.two").toString().toByteArray()
        val saved=JSONObject(bytes.inputStream().layoutText())
        val plan=CopyPlan.checkFile(saved,"org.two"){""}
        assertEquals("org.two",plan.packages.single().pkg)
        assertEquals(1,plan.packages.single().active)
        assertEquals("重装",plan.packages.single().modes.last().name)
        assertThrows(IllegalArgumentException::class.java){CopyPlan.checkFile(saved,"absent"){""}}
    }
    @Test fun rejectCorruptionBeforeWriting(){
        val saved=bundle("org.one","org.two")
        assertThrows(IllegalArgumentException::class.java){CopyPlan.checkFile(saved,""){if(it.contains("org.two"))"bad" else ""}}
        assertThrows(IllegalArgumentException::class.java){CopyPlan.checkFile(bundle("org.one","org.one"),""){""}}
        saved.getJSONArray("packages").getJSONObject(0).put("package","other")
        assertThrows(IllegalArgumentException::class.java){CopyPlan.checkFile(saved,""){""}}
    }
    @Test fun keepOtherGames(){
        val remote=bundle("org.one","org.two")
        val local=bundle("org.two")
        local.getJSONArray("packages").getJSONObject(0).put("active",0)
        val plan=CopyPlan.checkFile(mergeForUpload(local,remote,"org.two"),""){""}
        assertEquals(mapOf("org.one" to 1,"org.two" to 0),plan.packages.associate{it.pkg to it.active})
    }
    @Test fun collisionSafe(){
        assertEquals("游戏 (2)",uniqueTitle("游戏",setOf("游戏","游戏 (1)")))
        val name="x".repeat(32)
        assertTrue(uniqueTitle(name,setOf(name)).length<=32)
    }
    @Test fun preventLostUpdates(){
        assertEquals("If-None-Match" to "*",writeCondition(false,null))
        assertEquals("If-Match" to "\"abc\"",writeCondition(true,"\"abc\""))
        for(tag in listOf(null,"*","W/\"abc\"","\"a\\nb\"".replace("\\n","\n"))){
            assertThrows(IllegalArgumentException::class.java){writeCondition(true,tag)}
        }
    }
    @Test fun sizeLimit(){
        assertThrows(IllegalArgumentException::class.java){ByteArray(COLLECTION_LIMIT+1).inputStream().layoutText()}
    }
}
